use super::*;
use agents::usage::{Book, Rule, Target, Tokens, cost, decimal, today};
use std::collections::BTreeMap;

const PAGE: usize = 24;

#[derive(Default)]
enum View {
    #[default]
    Activity,
    Models,
    Edit(Target, String),
}

pub(super) struct Billing {
    filter: Entity<TextInput>,
    prices: [Entity<TextInput>; 4],
    view: View,
    clear: bool,
    shown: usize,
}

impl Billing {
    pub(super) fn new(cx: &mut Context<Utility>) -> Self {
        let filter = input(
            cx,
            "Usage filter",
            "Filter by date, connection, model or task",
        );
        cx.observe(&filter, |me, _, cx| {
            if let Some(b) = &mut me.billing {
                b.shown = PAGE;
            }
            cx.notify();
        })
        .detach();
        let prices = [
            input(cx, "Input price per million", "Unknown"),
            input(cx, "Output price per million", "Unknown"),
            input(cx, "Daily spending limit", "No limit"),
            input(cx, "Daily request limit", "No limit"),
        ];
        Self {
            filter,
            prices,
            view: View::Activity,
            clear: false,
            shown: PAGE,
        }
    }

    fn edit(
        &mut self,
        model: Target,
        name: String,
        rule: Rule,
        window: &Window,
        cx: &mut Context<Utility>,
    ) {
        let values = [
            rule.rates.map(|p| decimal(p.0)),
            rule.rates.map(|p| decimal(p.1)),
            rule.dollars.map(decimal),
            rule.requests.map(|n| n.to_string()),
        ];
        for (field_view, value) in self.prices.iter().zip(values) {
            fill(field_view, &value.unwrap_or_default(), window, cx);
        }
        self.view = View::Edit(model, name);
        cx.notify();
    }

    fn fields(
        &self,
        model: &Target,
        name: &str,
        t: &'static Theme,
        cx: &mut Context<Utility>,
    ) -> AnyElement {
        let one = |n: usize, id: &'static str, label: &'static str| {
            div().flex_1().min_w_0().child(note(t, label)).child(field(
                t,
                id,
                label,
                &self.prices[n],
            ))
        };
        let target = model.clone();
        let wipe = model.clone();
        panel(t).child(heading(format!("{name} · {}",model.1)))
            .child(note(t,"Prices in USD per million tokens. Estimates use these prices for all dates."))
            .child(line().child(one(0,"usage-input-price","Input price per million")).child(one(1,"usage-output-price","Output price per million")))
            .child(line().child(one(2,"usage-dollar-stop","Daily spending limit · USD")).child(one(3,"usage-call-stop","Daily request limit")))
            .child(note(t,"Limits reset at local midnight for this connection and model. Retries and background requests count. The last request can exceed the spending limit. Missing token counts pause further spending."))
            .child(note(t,"Private requests aren’t recorded and only work with models without limits. Your provider may charge other fees."))
            .child(line()
                .child(button("usage-remove-rule",t,"Remove prices and limits",Weight::Plain).on_press(cx.listener(move|me,_,_,cx|me.save_rule(wipe.clone(),true,cx))))
                .child(div().flex_1())
                .child(button("usage-cancel-edit",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.choose_view(View::Models,cx))))
                .child(button("usage-save",t,"Save",Weight::Quiet).on_press(cx.listener(move|me,_,_,cx|me.save_rule(target.clone(),false,cx)))))
            .into_any_element()
    }
}

fn totals(t: Tokens) -> String {
    let mut parts = vec![
        requests(t.calls),
        format!("{} in · {} out", t.input, t.output),
    ];
    if t.pending > 0 {
        parts.push(format!("{} pending", t.pending));
    }
    if t.unknown > t.pending {
        parts.push(format!("{} missing usage", t.unknown - t.pending));
    }
    if t.rate > 0 {
        parts.push(format!("{} provider rate limits", t.rate));
    }
    if t.credit > 0 {
        parts.push(format!("{} provider credit limits", t.credit));
    }
    parts.join("  ·  ")
}

fn caps(rule: Rule) -> String {
    let mut options = vec![];
    if let Some(max) = rule.requests {
        options.push(format!("{} daily", requests(max)));
    }
    if let Some(max) = rule.dollars {
        options.push(format!("USD {} daily", decimal(max)));
    }
    if let Some((i, o)) = rule.rates {
        options.push(format!(
            "USD {} in / {} out per million",
            decimal(i),
            decimal(o)
        ));
    }
    if options.is_empty() {
        return "No prices or limits".into();
    }
    options.join("  ·  ")
}

fn destinations(a: &agents::Agents, usage: &Book) -> BTreeMap<Target, String> {
    let mut choices = BTreeMap::new();
    for (r, _) in usage.rows() {
        if !r.target.0.is_empty() {
            choices.insert(r.target.clone(), r.provider.clone());
        }
    }
    for key in usage.rules.keys() {
        choices
            .entry(key.clone())
            .or_insert_with(|| "Disconnected".into());
    }
    for source in &a.connections().sources {
        for model in &source.models {
            choices.insert(
                (a.usage_source(&source.id).to_owned(), model.id.clone()),
                source.name.clone(),
            );
        }
        if let Some(image) = &a.connections().image
            && source.id == image.0
        {
            choices.insert(image.clone(), source.name.clone());
        }
    }
    for account in a.loop_accounts() {
        for model in &account.models {
            choices.insert(
                (a.usage_source(&account.id).to_owned(), model.id.clone()),
                account.maker.to_string(),
            );
        }
    }
    choices
}

impl Utility {
    fn choose_view(&mut self, view: View, cx: &mut Context<Self>) {
        let Some(b) = &mut self.billing else {
            return;
        };
        b.view = view;
        b.clear = false;
        b.shown = PAGE;
        self.status = None;
        cx.notify();
    }

    fn save_rule(&mut self, target: Target, remove: bool, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let Some(b) = &self.billing else {
            return;
        };
        if b.prices.iter().any(|e| e.read(cx).composing()) {
            return;
        }
        let text = |n: usize| b.prices[n].read(cx).text();
        let parsed = if remove {
            Ok(Rule::default())
        } else {
            Rule::parse(text(0), text(1), text(2), text(3))
        };
        self.status =
            match parsed.and_then(|rule| a.update(cx, |a, cx| a.price_model(target, rule, cx))) {
                Ok(()) => {
                    self.choose_view(View::Models, cx);
                    Some(if remove {
                        "Prices and limits removed."
                    } else {
                        "Saved on this device."
                    })
                }
                Err(error) => Some(error),
            };
        cx.notify();
    }

    pub(super) fn usage(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let (Some(b), Some(a)) = (&self.billing, agents::global(cx)) else {
            return note(t, "Usage is unavailable.").into_any_element();
        };
        let a = a.read(cx);
        let usage = a.usage();
        let query = b.filter.read(cx).text().trim().to_lowercase();
        let mut root = div().flex().flex_none().flex_col().gap(px(14.));
        if let View::Edit(model, name) = &b.view {
            return root
                .child(b.fields(model, name, t, cx))
                .children(self.status.map(|s| note(t, s)))
                .into_any_element();
        }
        let models = matches!(b.view, View::Models);
        let has = usage.rows().next().is_some();
        let mut summary = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(10.))
            .child(
                line()
                    .child(
                        woven_ui::settings::choice_bar(
                            t,
                            "usage-pages",
                            "Usage",
                            [
                                ("usage-activity", "Activity"),
                                ("usage-prices", "Prices and limits"),
                            ],
                            if models {
                                "usage-prices"
                            } else {
                                "usage-activity"
                            },
                        )
                        .on_change(cx.listener(
                            |me, key: &woven_ui::woven_primitives::prelude::Key, _, cx| {
                                me.choose_view(
                                    if key.as_ref() == "usage-prices" {
                                        View::Models
                                    } else {
                                        View::Activity
                                    },
                                    cx,
                                );
                            },
                        )),
                    )
                    .child(div().flex_1())
                    .when(!models && has, |el| {
                        el.child(
                            button("usage-copy", t, "Copy all as CSV", Weight::Plain).on_press(
                                cx.listener(|me, _, _, cx| {
                                    if let Some(a) = agents::global(cx) {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            a.read(cx).usage().csv(),
                                        ));
                                        me.status = Some("Copied all usage rows.");
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                        .child(
                            button(
                                "usage-clear",
                                t,
                                if b.clear { "Cancel" } else { "Clear all…" },
                                Weight::Plain,
                            )
                            .on_press(cx.listener(|me, _, _, cx| {
                                if let Some(b) = &mut me.billing {
                                    b.clear = !b.clear;
                                }
                                me.status = None;
                                cx.notify();
                            })),
                        )
                    }),
            )
            .when(b.clear && has, |el| {
                el.child(note(
                    t,
                    "Clear usage and restart today’s counters? Saved prices and limits will stay.",
                ))
                .child(
                    line().child(
                        button(
                            "usage-confirm",
                            t,
                            "Clear usage and reset counters",
                            Weight::Quiet,
                        )
                        .on_press(cx.listener(|me, _, _, cx| {
                            if let Some(a) = agents::global(cx) {
                                me.status = a.update(cx, |a, cx| a.clear_usage(cx)).err();
                            }
                            if let Some(b) = &mut me.billing {
                                b.clear = false;
                            }
                            cx.notify();
                        })),
                    ),
                )
            })
            .children(self.status.map(|s| note(t, s)))
            .when(has || models || !query.is_empty(), |el| {
                el.child(search_field(t, "usage-search", "Usage filter", &b.filter))
            });
        let mut shown = 0;
        let mut results = list_block(t);
        if models {
            summary = summary.child(note(
                t,
                "Choose a model to set daily spending and request limits for this device.",
            ));
            let day = today();
            for (model, provider) in destinations(a, &usage) {
                let label = format!("{provider} · {}", model.1);
                if !query.is_empty() && !label.to_lowercase().contains(&query) {
                    continue;
                }
                shown += 1;
                if shown > b.shown {
                    continue;
                }
                let counts = usage.totals(&day, &model);
                let rule = usage.rule(&model);
                let cost = rule
                    .estimate(counts)
                    .map(|n| format!(" · est. USD {}", cost(n)))
                    .unwrap_or_default();
                results = results.child(
                    line()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(title(label))
                                .child(note(t, caps(rule)))
                                .when(counts.calls > 0, |el| {
                                    el.child(note(t, format!("Today · {}{cost}", totals(counts))))
                                }),
                        )
                        .child(
                            button(("usage-edit", shown), t, "Edit", Weight::Quiet).on_press(
                                cx.listener(move |me, _, window, cx| {
                                    if let Some(b) = &mut me.billing {
                                        b.edit(model.clone(), provider.clone(), rule, window, cx);
                                        me.status = None;
                                    }
                                }),
                            ),
                        ),
                );
            }
        } else {
            let mut total = Tokens::default();
            let mut usd = 0u128;
            let mut unpriced = 0u64;
            for (r, counts) in usage.rows() {
                let label = format!("{} · {}", r.provider, r.target.1);
                let work = format!("{} · {}", r.day, r.work);
                if !query.is_empty() && !format!("{label} {work}").to_lowercase().contains(&query) {
                    continue;
                }
                shown += 1;
                total.add(*counts);
                let estimate = usage.rule(&r.target).estimate(*counts);
                if let Some(n) = estimate {
                    usd = usd.saturating_add(n);
                } else {
                    unpriced = unpriced.saturating_add(counts.calls);
                }
                if shown > b.shown {
                    continue;
                }
                results = results.child(
                    line()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(title(label))
                                .child(note(t, work))
                                .child(note(t, totals(*counts))),
                        )
                        .child(note(
                            t,
                            estimate
                                .map(|n| format!("Est. USD {}", cost(n)))
                                .unwrap_or_else(|| "Cost unknown".into()),
                        )),
                );
            }
            summary=summary.child(note(t,"Includes background requests on this device. Excludes private chats and sessions run outside the browser."))
                .when(total.calls>0,|el|el.child(title(totals(total))).child(note(t,if total.calls==unpriced{"Cost unknown".into()}else if unpriced==0{format!("Estimated at current prices · USD {}",cost(usd))}else{format!("Est. USD {} plus {} with unknown cost",cost(usd),requests(unpriced))})));
        }
        if shown == 0 {
            results=results.child(note(t,if !query.is_empty(){"No matches. Try another date, model or connection."}else if models{"Add a connection in Models to set prices and daily limits."}else{"No requests yet. When you use a connected model, its activity will appear here."}));
        }
        if shown > b.shown {
            results = results.child(
                line().child(
                    button(
                        "usage-more",
                        t,
                        format!("Show more · {} remaining", shown - b.shown),
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(|me, _, _, cx| {
                        if let Some(b) = &mut me.billing {
                            b.shown += PAGE;
                        }
                        cx.notify();
                    })),
                ),
            );
        }
        root = root.child(summary).child(results);
        root.into_any_element()
    }
}
