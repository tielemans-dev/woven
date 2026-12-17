use std::path::PathBuf;
use std::sync::mpsc;

use gpui::Context;

use super::files::read::Pdf;
use super::{Act, Agents, ToolResult};

pub(super) type PdfDone = Box<dyn FnOnce(&mut Agents, Pdf, &mut Context<Agents>)>;

pub(super) struct PdfReading {
    pub agent: String,
    pub connection: u64,
    pub reply: mpsc::Sender<ToolResult>,
    pub done: PdfDone,
}

pub(super) struct Putting {
    pub act: Act,
    pub names: Vec<String>,
    pub site: String,
    pub into: PathBuf,
}

pub(super) const NO_FILES: &str =
    "Not done: this task has no file tools. Go on without the file, or ask the user for it.";

pub(super) const REACH_CHANGED: &str = "Not done: the user changed what this task can reach \
     while this was under way. Try again if you still need it.";

impl Agents {
    pub(super) fn has_files(&self, agent: &str) -> bool {
        self.task(agent).is_some_and(|task| {
            task.cli().is_some() && task.folder_session.is_none() && !self.explicit_return(agent)
        })
    }

    pub(super) fn read_pdf(
        &mut self,
        (agent, connection, reply): (&str, u64, &mpsc::Sender<ToolResult>),
        bytes: &[u8],
        first: usize,
        count: usize,
        done: impl FnOnce(&mut Self, Pdf, &mut Context<Self>) + 'static,
    ) -> bool {
        let read = self.browser.pdf_read(bytes, first, count);
        if read != 0 {
            let reading = PdfReading {
                agent: agent.into(),
                connection,
                reply: reply.clone(),
                done: Box::new(done),
            };
            self.in_flight.pdf_reading.insert(read, reading);
        }
        read != 0
    }

    pub fn pdf_read_done(&mut self, read: u64, pdf: Pdf, cx: &mut Context<Self>) {
        if let Some(reading) = self.in_flight.pdf_reading.remove(&read) {
            (reading.done)(self, pdf, cx);
        }
    }

    pub fn file_field_done(
        &mut self,
        field: u64,
        result: i32,
        count: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(putting) = self.in_flight.putting.remove(&field) else {
            return;
        };
        #[cfg(unix)]
        self.put_done(putting, result, count, cx);
        #[cfg(not(unix))]
        let _ = (putting, result, count, cx);
    }
}

#[cfg(unix)]
mod unix {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;

    use gpui::Context;
    use serde_json::Value;

    use super::{NO_FILES, Putting, REACH_CHANGED};
    use crate::agents::files::give::words::{self as upload_words, NotUploaded};
    use crate::agents::files::give::{self, NotGiven, Reach};
    use crate::agents::files::resolve::NeverIds;
    use crate::agents::files::tool::{self, Got, NotRead};
    use crate::agents::files::{Listed, Never, Op, Refused, Row, shown_name, words};
    use crate::agents::tier::Tier;
    use crate::agents::wall::Granted;
    use crate::agents::{Act, Agents, ToolResult, site};

    #[derive(Clone, PartialEq)]
    pub(in crate::agents) struct Reaches {
        tier: Tier,
        folder: Option<Granted>,
        row: Row,
        version: u64,
        attached: Option<PathBuf>,
        tasks: PathBuf,
    }

    impl Reaches {
        fn folders(&self) -> Vec<Listed> {
            (self.folder.iter())
                .map(|folder| Listed::of(folder, self.row))
                .collect()
        }

        fn with<T>(&self, with: impl FnOnce(&Reach) -> T) -> T {
            let never = Never::here(Some(self.tasks.clone()));
            let never_ids = NeverIds::of(&never.by_identity());
            let folders: Vec<Listed> = (self.folder.iter())
                .filter(|folder| folder.still_picked())
                .map(|folder| Listed::of(folder, self.row))
                .collect();
            let reach = Reach {
                tier: self.tier,
                folders: &folders,
                attached: self.attached.as_deref(),
                never: &never,
                never_ids: &never_ids,
            };
            with(&reach)
        }
    }

    impl Agents {
        fn reaches(&self, agent: &str) -> Option<Reaches> {
            let task = self.task(agent).filter(|_| self.has_files(agent))?;
            Some(Reaches {
                tier: task.tier,
                folder: task.files.folder.clone(),
                row: task
                    .files
                    .folder
                    .as_ref()
                    .map_or(Row::Read, |folder| self.folder_row(folder)),
                version: task.file_version,
                attached: task.files.attached.clone(),
                tasks: self.tasks_dir(),
            })
        }

        fn still_reaches(&self, agent: &str, began: &Reaches) -> bool {
            self.reaches(agent).as_ref() == Some(began)
                && began.folder.as_ref().is_none_or(Granted::still_picked)
        }

        pub(in crate::agents) fn read_file(
            &mut self,
            agent: &str,
            connection: u64,
            call: u64,
            arguments: &Value,
            reply: mpsc::Sender<ToolResult>,
            cx: &mut Context<Self>,
        ) {
            let Some(reaches) = self.reaches(agent) else {
                _ = reply.send(ToolResult::error(NO_FILES));
                return;
            };
            let asked = match tool::asked(arguments, &reaches.folders()) {
                Ok(asked) => asked,
                Err(told) => {
                    _ = reply.send(ToolResult::error(told));
                    return;
                }
            };
            let (agent, first, count) = (agent.to_string(), asked.first, asked.count);
            let began = reaches.clone();
            let reading = (cx.background_executor())
                .spawn(async move { reaches.with(|reach| tool::read(&asked, reach)) });
            cx.spawn(async move |agents, cx| {
                let read = reading.await;
                _ = agents.update(cx, |agents, cx| {
                    let name = read.name.clone();
                    if !agents.still_reaches(&agent, &began) {
                        agents.read_stale(&agent, connection, call, &name, &reply);
                        cx.notify();
                        return;
                    }
                    match read.got {
                        Ok(Got::Pdf(bytes)) => {
                            let reply_pdf = reply.clone();
                            let (agent_pdf, name_pdf) = (agent.clone(), name.clone());
                            let began_pdf = began.clone();
                            let done = move |agents: &mut Agents, pdf, _: &mut Context<Agents>| {
                                if !agents.still_reaches(&agent_pdf, &began_pdf) {
                                    let (agent, name) = (&agent_pdf, &name_pdf);
                                    agents.read_stale(agent, connection, call, name, &reply_pdf);
                                    return;
                                }
                                let answer = tool::pdf_answer(&pdf, first).map_err(NotRead::Unread);
                                let ended =
                                    answer.as_ref().map(|read| read.cut).map_err(|not| *not);
                                agents.read_ended(&agent_pdf, connection, call, &name_pdf, ended);
                                _ = reply_pdf.send(match answer {
                                    Ok(read) => ToolResult {
                                        pictures: read.pictures,
                                        ..ToolResult::text(read.text)
                                    },
                                    Err(not) => ToolResult::error(tool::told(not)),
                                });
                            };
                            let by = (agent.as_str(), connection, &reply);
                            if !agents.read_pdf(by, &bytes, first, count, done) {
                                agents.read_ended(
                                    &agent,
                                    connection,
                                    call,
                                    &name,
                                    Err(NotRead::Failed),
                                );
                                _ = reply.send(ToolResult::error(tool::told(NotRead::Failed)));
                            }
                        }
                        Ok(Got::Text(text)) => {
                            agents.read_ended(&agent, connection, call, &name, Ok(None));
                            _ = reply.send(ToolResult::text(text));
                        }
                        Ok(Got::Picture(picture)) => {
                            agents.read_ended(&agent, connection, call, &name, Ok(None));
                            use base64::Engine as _;
                            let jpeg =
                                base64::engine::general_purpose::STANDARD.encode(&picture.jpeg);
                            _ = reply.send(ToolResult {
                                pictures: vec![jpeg],
                                ..ToolResult::text(format!(
                                    "The picture, {} by {} pixels as you see it.",
                                    picture.width, picture.height
                                ))
                            });
                        }
                        Err(not) => {
                            agents.read_ended(&agent, connection, call, &name, Err(not));
                            _ = reply.send(ToolResult::error(tool::told(not)));
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }

        fn read_stale(
            &mut self,
            agent: &str,
            connection: u64,
            call: u64,
            name: &str,
            reply: &mpsc::Sender<ToolResult>,
        ) {
            self.name_step(agent, call, name, words::failed(words::Step::Read(name)));
            self.note(agent, connection, "read_file", "", REACH_CHANGED);
            _ = reply.send(ToolResult::error(REACH_CHANGED));
        }

        fn read_ended(
            &mut self,
            agent: &str,
            connection: u64,
            call: u64,
            name: &str,
            read: Result<Option<(usize, usize, usize)>, NotRead>,
        ) {
            self.name_step(agent, call, name, tool::line(name, read));
            let refused = read.err().map(tool::told).unwrap_or_default();
            self.note(agent, connection, "read_file", "", &refused);
        }

        pub(in crate::agents) fn upload_files(
            &self,
            agent: &str,
            arguments: &Value,
        ) -> Option<Result<Vec<String>, String>> {
            let files = arguments.get("files")?;
            if !self.has_files(agent) {
                return Some(Err(NO_FILES.into()));
            }
            let paths: Option<Vec<String>> = (files.as_array().into_iter().flatten())
                .map(|path| path.as_str().map(String::from))
                .collect();
            Some(match paths {
                Some(paths) if !paths.is_empty() => Ok(paths),
                _ => Err("upload's files takes the paths of the files to put in the field.".into()),
            })
        }

        pub(in crate::agents) fn put_files(
            &mut self,
            act: Act,
            field: u64,
            many: bool,
            cx: &mut Context<Self>,
        ) {
            let site = site(&self.browser.tab(act.tab, cx).url);
            let Some(reaches) = self.reaches(&act.agent) else {
                self.browser.file_field_drop(field);
                _ = act.reply.send(ToolResult::error(NO_FILES));
                return;
            };
            self.uploads += 1;
            let into = tool::uploads(&reaches.tasks, &act.agent).join(self.uploads.to_string());
            let folders = reaches.folders();
            let began = reaches.clone();
            let paths: Vec<PathBuf> = (act.give.iter())
                .map(|path| match Path::new(path).is_absolute() {
                    true => PathBuf::from(path),
                    false => folders
                        .first()
                        .map_or(PathBuf::from(path), |folder| folder.root().join(path)),
                })
                .collect();
            let request = self.next_request;
            self.next_request += 1;
            self.in_flight.describing.insert(request, act);
            let (copies_into, paths_in) = (into.clone(), paths.clone());
            let giving = (cx.background_executor()).spawn(async move {
                reaches.with(|reach| give::give(&paths_in, many, reach, &copies_into))
            });
            cx.spawn(async move |agents, cx| {
                let given = giving.await;
                _ = agents.update(cx, |agents, cx| {
                    let Some(act) = agents.in_flight.describing.remove(&request) else {
                        agents.browser.file_field_drop(field);
                        give::forget(&into);
                        return;
                    };
                    let names = match &given {
                        Ok(copies) => copies.iter().map(|copy| shown_name(copy)).collect(),
                        Err(_) => paths.iter().map(|path| shown_name(path)).collect(),
                    };
                    let putting = Putting {
                        act,
                        names,
                        site,
                        into,
                    };
                    if !agents.upload_still_allowed(&putting.act, cx) {
                        agents.not_put(putting, NotUploaded::FieldGone, field, cx);
                        cx.notify();
                        return;
                    }
                    if given.is_ok() && !agents.still_reaches(&putting.act.agent, &began) {
                        let changed = NotGiven::File {
                            index: 0,
                            why: Refused::Changed,
                        };
                        agents.not_put(putting, NotUploaded::Given(changed), field, cx);
                        cx.notify();
                        return;
                    }
                    match given {
                        Ok(copies) if agents.browser.file_field_put(field, &copies) => {
                            log!(
                                "browser: agent {} puts {} files in {field}",
                                putting.act.agent,
                                copies.len()
                            );
                            agents.in_flight.putting.insert(field, putting);
                        }
                        Ok(_) => agents.not_put(putting, NotUploaded::FieldGone, field, cx),
                        Err(not) => agents.not_put(putting, NotUploaded::Given(not), field, cx),
                    }
                    cx.notify();
                });
            })
            .detach();
        }

        pub(in crate::agents) fn put_done(
            &mut self,
            putting: Putting,
            result: i32,
            count: usize,
            cx: &mut Context<Self>,
        ) {
            const PUT: i32 = 0;
            const LEFT: i32 = 2;
            match result {
                PUT => {
                    let names: Vec<&str> = putting.names.iter().map(String::as_str).collect();
                    let line = upload_words::uploading(&names, &putting.site, true);
                    self.upload_ended(&putting, line, "");
                    let files = match count {
                        1 => "1 file".to_string(),
                        count => format!("{count} files"),
                    };
                    _ = putting.act.reply.send(ToolResult::text(format!(
                        "Put {files} in the field. The site can read them now. Take a snapshot to check the page."
                    )));
                }
                LEFT => self.not_put(putting, NotUploaded::FieldGone, 0, cx),
                _ => {
                    give::forget(&putting.into);
                    let line = (upload_words::not_uploaded(
                        &putting.names.iter().map(String::as_str).collect::<Vec<_>>(),
                        &putting.site,
                        NotUploaded::FieldGone,
                    ))
                    .unwrap_or_default();
                    let told = "Not done: the files didn't go into the field.";
                    self.upload_ended(&putting, line, told);
                    _ = putting.act.reply.send(ToolResult::error(told));
                }
            }
        }

        fn not_put(
            &mut self,
            putting: Putting,
            why: NotUploaded,
            field: u64,
            _: &mut Context<Self>,
        ) {
            if field != 0 {
                self.browser.file_field_drop(field);
            }
            give::forget(&putting.into);
            let names: Vec<&str> = putting.names.iter().map(String::as_str).collect();
            let line = upload_words::not_uploaded(&names, &putting.site, why).unwrap_or_default();
            let told = match why {
                NotUploaded::FieldGone => {
                    "Not done: the page changed before the files went in. Take a snapshot and try again.".to_string()
                }
                NotUploaded::Given(NotGiven::None) => "upload's files takes the paths of the files to put in the field.".into(),
                NotUploaded::Given(NotGiven::Many) => {
                    "Not done: this field takes one file. Upload one.".into()
                }
                NotUploaded::Given(NotGiven::File {
                    why: Refused::Changed,
                    ..
                }) => REACH_CHANGED.into(),
                NotUploaded::Given(NotGiven::File { why, .. }) => words::told(Op::Read, why),
                NotUploaded::Given(NotGiven::Copy { .. }) => {
                    "Not done: the file couldn't be copied for the page. Go on without it.".into()
                }
            };
            self.upload_ended(&putting, line, &told);
            _ = putting.act.reply.send(ToolResult::error(told));
        }

        fn upload_ended(&mut self, putting: &Putting, line: String, refused: &str) {
            let act = &putting.act;
            self.name_step(&act.agent, act.call, &putting.names.join(", "), line);
            let entry = ("", Vec::new(), "");
            let names = putting.names.join(", ");
            let by = (act.connection, act.tab);
            self.as_call(act.call, |agents| {
                agents.note_entry(
                    &act.agent,
                    by,
                    "upload",
                    &putting.site,
                    &names,
                    refused,
                    entry,
                )
            });
        }
    }
}
