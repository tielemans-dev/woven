# woven-primitives catalog

Headless, themeable GPUI primitives: `use woven_primitives as wp;` then `wp::init(cx)` once at startup (vocabulary in `README.md`). Keep this file in sync when adding a primitive (see AGENTS.md).

"pure" means a machine with no entity or window state, driven by `now: Instant` or plain inputs and unit-testable without a window.

## Foundation

| Module | Main types / fns | What it does |
|---|---|---|
| `a11y` | `node`, `toggled`, `labelled`, `range`, `orientation`, `in_set`, `shortcut` | `node(id, Role)` makes every primitive root (id, role, relative, probe mark); other fns set ARIA-like props. |
| `actions` | `FocusNext`, `FocusPrev`, `Move*`, `Page*`, `Extend*`, `SelectAll`, `Activate`, `Increment*`, `Decrement*`, `Expand`, `Collapse`, `WP_*` contexts, `bindings`, `bind_keys` | Discrete key actions and the `WpFocusScope`/`WpList`/`WpTree`/`WpRoving`/`WpRange`/`WpTextInput`/rtl contexts. |
| `bind` | `Controlled<T>`, `Bound<T>` (`get`, `latest`, `set`), `keyed`, `keyed_when`, `keyed_creations`, `Callback<T>` (`OnChange<T>` alias) | Controlled/uncontrolled value binding; `Bound::latest` reads the slot's fresh value within a frame; `keyed` holds interaction state in a keyed entity; `keyed_when(id, slot, want, keep, ..)` is the lazy form: it creates the entity only while `want`, keeps it while `keep(&state, cx)`, then drops back to `None` (closed overlays hold nothing); `keyed_creations()` counts both while `probe` is enabled; `Callback<T>` is the shared `Rc<dyn Fn(&T, &mut Window, &mut App)>` handler type (also `Callback<[Key]>`). |
| `collection` | `Collection`, `Key`, `ItemMeta`, `ItemKind`, `CollectionNav`, `NavKey`, `NavLayout`, `Ends`, `TreeMove` | pure. Keyboard navigation over linear, grid and tree item lists; skips disabled and non-navigable rows. |
| `corridor` | `HoverCorridor`, `Verdict`, `SLACK` | pure. Safe-triangle hover corridor from trigger to its floating content. |
| `dismiss` | `DismissStack`, `LayerOptions`, `LayerToken`, `LayerId`, `DismissOn`, `Escape`, `Close`, `Why`, `By`, `press_closes` | Per-window layer stack: escape routing, outside-press rules (primary button only; a press outside a modal first closes the dismissible popup above it), close reasons and policies (`POPOVER`, `MENU`, `MODAL`, `ALERT`, `TOOLTIP`). |
| `drag` | `DragSession`, `DRAG_THRESHOLD`, `scrub`, `scrub_with_end` | Pointer drag threshold session (pure) plus window-level scrub helpers for sliders and splitters. |
| `focus` | `FocusScope`, `FocusReturn` (`untouched`), `Returned`, `Remembered`, `GiveFocus`, `focus_handle`, `keyed_focus`, `keep_focus`, `tab_keys` | Tab-wrapping focus scope, focus restore on overlay close, keyed persistent focus handles for `RenderOnce` primitives, and `keep_focus` (a left press that never moves focus). |
| `highlight` | `Highlight` | pure. Active-descendant highlight that tracks pointer vs keyboard source. |
| `hover` | `Hovering`, `hoverable`, `hoverable_with_ancestors`, `hover_enter`, `hover_leave`, `hover_close`, `OnHoverChange` | Wires `Intent`, `HoverGroup` and `HoverCorridor` to element hover events with one-shot timers. |
| `hover_intent` | `Intent`, `HoverGroup`, `Next` | pure. Open delay, grace and warm-group timing for tooltips and hover cards. |
| `modal` | `Modal` (`on_open_change_complete`) | Modal overlay builder (scrim, side, focus, settling) on top of `popup::drive`; used by dialogs and sheets. A backdrop dismiss needs the press to start and end outside. |
| `modality` | `Modality`, `FocusModality`, `modality`, `is_keyboard`, `is_touch`, `focus_ring`, `focus_ring_inset` | Tracks keyboard/pointer/touch input to show focus rings only for keyboard. |
| `motion` | `Curve`, `SMALL`, `LARGE`, `cubic_bezier`, `eased`, `small`, `large`, `now`, `start`, `scale`, `offset`, `Transition`, `Shown`, `drive`, `reveal`, `SNAPPY`, `Spring`, `Glide`, `glide`, `Shake`, `shake`, `shake_offset`, `SHAKE_DURATION`, `SHAKE_AMPLITUDE`, `PRESS_SCALE`, `Scaled`, `scaled` | Motion durations and easing curves; pure progress maths plus reduced-motion aware starts; `now(cx)` is the executor clock every primitive reads; `Transition` + `drive` + `reveal` give a measured-height `Presence` reveal (accordion, collapsible, scroll-area bars). `Spring` (pure, on gpui's `SpringConfig`) snaps on its first value and under reduced motion, keeps velocity when retargeted; `glide` drives a keyed `Glide` on the executor clock with one settle timer per change and none at rest (switch thumb). `shake` drives a keyed `Shake` (180 ms damped horizontal swing, 5 px) when its trigger changes: never on mount, one settle timer while moving, none at rest, still under reduced motion (invalid-field feedback). `scaled(child, factor)` paints its child through `window.with_scale` about its centre with no layout or hit-test change; it is the identity at a factor of 1, under reduced motion, or inside another `Scaled`. `PRESS_SCALE` is the 0.97 press scale. |
| `overlay` | `OverlayHost`, `OverlaySurface` (`window`, `offset`, `handles_window_blur`), `OverlaySpec`, `OverlayKind`, `AnchorSource`, `Backdrop`, `FocusPolicy`, `OverlayCx`, `Closer`, `InWindowHost`, `Fill` | A surface drawn in another window returns it from `window()` and its `offset()` (`surface_space + offset == owner_space`). It sets `frame.bounds` in owner space and hides on `close`. Return true from `handles_window_blur()` only if the host handles leaving the window family and application deactivation itself. |
| `placement` | `Placement`, `Side`, `Align`, `Collision`, `PlaceInput`, `Placed`, `place` | pure. Flip/shift/clamp placement maths for popper surfaces. |
| `popper` | `Popper`, `popper`, `PopperOptions`, `AnchorHandle` (`keyed`), `PopperPaint`, `viewport_anchor`, `slide_offset` | Positioned floating element with arrow, driven by `placement`. |
| `popup` | `Popup` (`on_open_change_complete`), `LayerConfig`, `LayerState` (`surface_window`), `SurfaceFn`, `CloseFn`, `OpenChangeFn` | Anchored overlay lifecycle: layer, presence, focus return, popper; the only way primitives open anchored overlays. `on_open_change_complete` fires once enter or exit motion settles. Lazy: a closed, settled popup holds no `LayerState` or focus handles. Cross-window surfaces take focus in their own window after it draws, route `focus_out`, outside presses (plus an owner-side sentinel) and window blur through the owner, open without enter motion, and close their surface if unmounted while open. |
| `presence` | `Presence`, `Phase` | pure. Mount/unmount phases with enter/exit progress. |
| `press` | `pressable`, `hit_slop_layer`, `TriggerWiring`, `TriggerElement`, `HoldRepeat`, `hold_to_repeat`, `assistive_click`, `HOLD_DELAY`, `HOLD_EVERY`, `OnPress` | Press handling (click, space, enter), overlay trigger wiring, and hold-to-repeat. `hit_slop_layer` adds an invisible absolute layer extending a control's click target by a slop on every side with no layout shift; clicks inside the visual box press once. |
| `range` | `snap_step`, `decimals`, `round_to` | pure. Numeric step snapping and precision for sliders, number fields and future numeric controls. |
| `probe` | `Mark`, `enable`, `track`, `marks`, `find`, `find_in` | Test and capture marks recording element bounds by id. |
| `roving` | `RovingFocus`, `Rove`, `rove`, `rove_on`, `focus_key`, `focused_key` | Roving-tabindex focus set (one tab stop, disabled items, arrow stepping); `rove` syncs focus then moves to the key a picker (or `Rove::pick`) chooses, `rove_on` binds that to an action; entity helpers move focus to a key or read the synced focused key. |
| `selection` | `SelectionModel`, `SelectionMode` | pure. Single/multiple selection with anchor, range extend (a new range replaces the last one and keeps what was selected before it), `select_all`, `toggle_select_all`. |
| `slide` | `Slide`, `slide`, `Sliding` (`item`, `frame`, `ghost`, `ghost_box`) | Measured gliding indicator for tabs and segmented controls: rests inside its selected item; on a selection change it springs a ghost box from the old item's rect to the new one; snaps on resize, unmeasured items and reduced motion. |
| `settling` | `Settling`, `SETTLING` | pure. Settling-window clock (e.g. suppress clicks right after open). |
| `styling` | `Styling<S, P>`, `Primitive`, `part_id`, `item_id`, `part_item_id`, `impl_primitive!` | Theme recipe, part closures and `Styled` refinement layering for every primitive. |
| `theme` | `Theme`, `ThemeMode`, `ThemeColors`, `ThemeRadii`, `ThemeSpace`, `ThemeText`, `ThemeShadows`, `ThemeMotion`, `ThemeSizes`, `RING_ALPHA`, `CORRIDOR` | Tokens only; `Theme::of/set/set_for_window`, `light`, `dark`, focus-ring shadows. |
| `typeahead` | `TypeAhead`, `TYPE_AHEAD_RESET` | pure. Type-to-find buffer over a `Collection`. |
| `window_ui` | `WindowUi` (`adopt`, `release`, `adopted`, `family_active`, `capture_keys`, `keys_captured`), `KeyCapture`, `CLOSE_LOG`, `defer_update`, `defer_notify` | Per-window service: dismiss stack, overlay host, tooltip group, composing flag, theme, typed slots, close log; deferred entity updates for focus-in/out handlers. An owner and the child windows it `adopt`s share one `WindowUi`; `release` un-adopts a pooled child, closing the owner releases all of them, and `family_active` says whether the active window shares it. A live `KeyCapture` token suppresses layer Escape handling (`WindowUi::escape`) and lets hosts skip global key interceptors while recording shortcuts or dragging. |

## Text

| Module | Main types / fns | What it does |
|---|---|---|
| `text::buffer` | `TextBuffer` | pure. Grapheme-aware text, selection, IME marked range, undo/redo, UTF-16 offsets, max length. |
| `text::input` | `TextInput`, `TextEvent`, `TextMode`, `TextFilter`, `TextTransform` | Entity that owns editing state, IME (`EntityInputHandler`), mask, multiline, caret blink, typed/paste `set_transform`; source of truth for text. |
| `text::hooks` | `TextHooks`, `keyed_input`, `wire_text`, `focus_input` | Keyed `TextInput` for `RenderOnce` fields plus change/submit/cancel/blur hooks rewired every frame. |
| `text::element` | `TextElement`, `TextPrepaint`, `CARET_WIDTH` | Paints text, selection and caret for a `TextInput`; hit-tests positions. |
| `text::keys` | `bindings`, `bind_keys`, `MULTILINE` | Text actions bound under the `WpTextInput` context (`woven_text::*`). |
| `text::words` | `word_start`, `word_end`, `previous_word_start`, `next_word_end`, `word_at` | pure. Unicode word-boundary helpers. |

## Controls

Area init binds `selectable_text` keys. Shared helpers in `controls::support`.

| Primitive | Path | Role | Key behaviours | Built on |
|---|---|---|---|---|
| `Button` | `controls::button` | Button | Space/Enter press; variants, loading, settling guard; `hit_slop`; `press_scale` (default 1, neutral; opt in with `PRESS_SCALE` for 0.97 while held) | `pressable`, `TriggerWiring`, `Settling` |
| `IconButton` | `controls::icon_button` | Button (via `Button`) | Icon-only `Button` with required aria label; `hit_slop`; `press_scale` (default 1, opt in) | `Button`, `TriggerWiring`, `Settling` |
| `Link` | `controls::link` | Link | Enter activates; `href`, underline, disabled | `pressable` |
| `Toggle` | `controls::toggle` | Button | Two-state pressed button; space/enter; `press_scale` (default 1, neutral; opt in with `PRESS_SCALE`) | `Controlled`, `pressable` |
| `ToggleGroup` | `controls::toggle_group` | Group (items Button) | Single or multiple; arrows move focus | `Controlled`, `RovingFocus`, `pressable` |
| `Checkbox` | `controls::checkbox` | CheckBox | Space toggles; indeterminate tri-state (`Toggled`); `read_only`; `hit_slop` | `Controlled`, `pressable` |
| `CheckboxGroup` | `controls::checkbox_group` | Group | Values set; parent checkbox reflects children; `read_only` | `Controlled`, `Bound` |
| `Switch` | `controls::switch` | Switch | Space toggles on/off; `read_only`; `hit_slop`; thumb springs (`SwitchSnapshot::progress`) | `Controlled`, `pressable`, `glide` |
| `RadioGroup` | `controls::radio_group` (item `RadioItem`) | RadioGroup, RadioButton | Arrows move and select; roving single stop; `read_only` | `Controlled`, `RovingFocus`, `WpRoving` |
| `Slider` | `controls::slider` (also `Scale`, `Thumb`) | Group, Slider | Arrows/page/home/end, drag scrub, marks, vertical, rtl; `read_only` | `Controlled`, `DragSession`, `scrub_with_end`, `WpRange` |
| `RangeSlider` | `controls::slider` | Group, Slider | Two thumbs with `min_gap`; `on_commit` on release; `read_only` | `Controlled`, `DragSession`, `WpRange` |
| `NumberField` | `controls::number_field` (`NumberModel`, `Format`) | SpinButton (steppers Button) | Up/down step, page large step, hold-repeat, scrub, parse/format; `read_only` | `Controlled`, `TextInput`, `hold_to_repeat`, `DragSession`, `WpRange` |
| `Field` | `controls::field` (`FieldProps`) | Group | Label, description, error wrapper for any control | `a11y::node` |
| `TextField` | `controls::text_field` | TextInput | Single/multi-line; submit, cancel, blur; mask, affixes; `read_only`; `shake_on_error` (default off) shakes the input when an error appears; `shake_nonce` shakes on demand | `TextInput`, `TextElement` |
| `SegmentedControl` | `controls::segmented_control` (`SegmentedItem`) | RadioGroup, RadioButton | Arrows select (rtl, vertical, `looping`), home/end, single stop, never deselects; `read_only`, `size`; indicator glides (`gliding`; on when themed, off under `.unstyled()` unless set) | `Controlled`, `RovingFocus`, `WpRoving`, `slide` |
| `SearchField` | `controls::search_field` | SearchInput (clear Button) | Clear button empties and fires `on_clear` | `TextInput`, `pressable` |
| `PasswordInput` | `controls::password_input` (`Reveal`) | PasswordInput, TextInput when revealed (toggle Button) | Masked by default, copy blocked while masked; toggle (`Reveal::Toggle`) or press-and-hold (`Reveal::Hold`) reveal keeps the caret in the input; Space/Enter flip a focused toggle; ignored while composing; `read_only`; `shake_on_error` (default off) shakes the input when an error appears; `shake_nonce` re-shakes a repeated error | `Controlled`, `TextInput`, `pressable` |
| `ColorPicker` | `controls::color_picker` (`Swatch`, `Channel`, `normalize_hex`, `parse_hex`, `to_hex`) | Group (swatches RadioGroup, RadioButton; Slider per channel) | Swatch grid is one stop, arrows move focus only, Space/Enter/click choose; hex field normalizes pastes and fires at 6 or 8 digits, reverts on blur; HSL/alpha sliders keep hue and saturation through black, white and grey; `on_commit`; `read_only` | `Controlled`, `RovingFocus`, `CollectionNav`, `TextInput`, `Slider` |
| `ShortcutRecorder` | `controls::shortcut_recorder` (`KeyChord`, `Capture`, `capture`) | Button | Click/Space/Enter arms key capture via `intercept_keystrokes` + `KeyCapture` (root bindings and enclosing dialog Escape paused while armed); records chord (`format_mac`/`format_standard`/`format_platform`), Escape cancels, Backspace/Delete clears (`clearable`), Tab/Shift+Tab pass, conflict check blocks commit, IME composing ignored | `Controlled`, `pressable`, `KeyCapture`, `WindowUi` |
| `SelectableText` | `controls::selectable_text` (`Selection`, `Spot`) | Label | Read-only selectable text; copy, select-all; spans | `keyed`, `WpSelectableText` keys |

## Overlays

Area init binds `down`/`up` on `WpMenuTrigger`, `shift-f10` on `WpContextArea`, global `f8` focus toasts. Menu engine lives in `overlays::menu`.

| Primitive | Path | Role | Key behaviours | Built on |
|---|---|---|---|---|
| `Dialog` | `overlays::dialog` | Dialog (Heading, Paragraph) | Modal; Escape and outside press close; focus trap and return | `Modal`, `TriggerWiring`, `DismissOn::MODAL` |
| `AlertDialog` | `overlays::alert_dialog` | AlertDialog | Backdrop press swallowed; Escape or cancel dismisses; confirm held 500 ms by settling; `OnAnswer` | `Modal`, `TriggerWiring`, `DismissOn::ALERT` |
| `Sheet` | `overlays::sheet` | Dialog | Edge-docked modal panel; `side`, `size` | `Modal`, `TriggerWiring` |
| `Popover` | `overlays::popover` | Dialog | Anchored; optional modal; arrow; Escape/outside close | `Popup`, `PopperOptions`, `TriggerWiring` |
| `Tooltip` | `overlays::tooltip` (`TooltipProvider`, `TooltipState`) | Tooltip | Hover/focus delay; warm group skips delay; shortcut hint; an unhovered, unfocused tooltip holds no entity (first hover arms it, state drops once closed) | `Popup`, `Intent`, `HoverGroup`, `Hovering`, `keyed_when` |
| `HoverCard` | `overlays::hover_card` (`HoverCardState`) | Group | Hover open/close delays; corridor keeps it open | `Popup`, `Intent`, `Hovering`, `hoverable` |
| `DropdownMenu` | `overlays::dropdown_menu` | Group (menu via `Menu`) | Down/up opens; menu keys; closes on select | `Popup`, `Menu`, `TriggerWiring`, `WpMenuTrigger` |
| `ContextMenu` | `overlays::context_menu` (`ContextState`) | Group (menu via `Menu`) | Right-click and `shift-f10` open at pointer; one open per window (a right-click elsewhere moves it); closed areas hold no menu state; `.focusable(true)` makes the area a tab stop (off by default); `.open_at(Option<Point>)` makes it controlled (one sheet-level menu for many cells) | `Popup`, `Menu`, `WpContextArea`, `keyed_when`, `WindowUi` slot |
| `Menubar` | `overlays::menubar` (`MenubarState`) | MenuBar, MenuItem | Left/right switch menus; down opens; hover-switch when open | `RovingFocus`, `Popup`, `Controlled` |
| `Menu` engine | `overlays::menu` (`MenuItem`, `MenuCheckbox`, `MenuRadioGroup`, `MenuSubmenu`, `MenuValues`) | Menu, MenuItem, MenuItemCheckBox, MenuItemRadio | Active-descendant nav, type-ahead, submenus with corridor, destructive items; per-item `close_on_select` | `CollectionNav`, `Highlight`, `TypeAhead`, `Popup`, `Intent`, `WpList` |
| `Toast` / `ToastRegion` / `Toaster` | `overlays::toast` (`ToastVariant`, `Corner`, `ToastId`, `ToastAction`, `Pause`) | Alert, Status, Group | `Toaster::of(window)` `show`/`dismiss`/`clear`; auto-dismiss, pause on hover/focus, `f8` focuses region | `Toaster` entity, `WindowUi` slot, `Popup`, `keyed` |

## Collections

Area init binds `up`/`down`/page on `WpSearchList`, `backspace`/`delete` `Remove` on `WpTagGroup`, and `alt-up`/`alt-down` (vertical) or `alt-left`/`alt-right` (horizontal), `alt-home`/`alt-end` and `escape` on `WpSortableList`.

| Primitive | Path | Role | Key behaviours | Built on |
|---|---|---|---|---|
| `ListBox` | `collections::list_box` (`ItemSnapshot`) | ListBox, ListBoxOption | Active descendant; single/multi select, shift-extend, type-ahead, virtualized | `CollectionNav`, `SelectionModel`, `TypeAhead`, `Highlight`, `WpList` |
| `Select` | `collections::select` | Button, ComboBox, ListBox, ListBoxOption | Trigger opens list; type-ahead; `clearable`; Enter/click picks; `icon`/`check` replace the `▾` chevron and `✓` mark | `Popup`, `CollectionNav`, `TypeAhead`, `Controlled` |
| `Combobox` | `collections::combobox` (`ComboboxState`) | ComboBox, ListBox, ListBoxOption | Typing filters; arrows move highlight; `allow_custom`, `empty` slot | `TextInput`, `Popup`, `Filter`, `CollectionNav`, `WpSearchList` |
| `CommandPalette` | `collections::command_palette` (`CommandState`, `CommandItem`, `CommandGroup`, `CommandRow`, `score`, `rank`) | Dialog, ListBox, ListBoxOption | Modal search list; ranked groups; Enter runs command | `Modal`, `TextInput`, `CollectionNav`, `WpSearchList` |
| `Tree` | `collections::tree` (`TreeState`) | Tree, TreeItem | Right/left expand/collapse; a press toggles a branch (`expand_on_press`); active descendant; selection; type-ahead | `CollectionNav`, `SelectionModel`, `TypeAhead`, `WpList WpTree` |
| `TagGroup` | `collections::tag_group` (`TagItem`) | ListBox, ListBoxOption, Button | Arrows roving; Backspace/Delete removes; selection | `RovingFocus`, `SelectionModel`, `Remove` |
| `Filter` | `collections::filter` (`Match`, `Hit`, `CustomFilter`; fns `sort`, `fold`, `contains`, `prefix`, `fuzzy`) | none | pure. Contains/prefix/fuzzy/custom matching with ranking | none |
| `SortableList` | `collections::sortable_list` (`SortableItem`, `ReorderEvent`, `SORT_THRESHOLD`; fns `target`, `slot_for`) | ListBox, ListBoxOption | Controlled order: `on_reorder` reports final `to`, `ReorderEvent::apply` moves it; Alt+Arrow/Alt+Home/End shift the focused item and focus follows it; pointer drag past 4 px shows an insertion line, Escape or a right press cancels; Space/Enter/click run `on_activate` | `RovingFocus`, `DragSession`, `scrub_with_end`, `WpRoving WpSortableList` |
| `VirtualList` | `collections::virtual_list` (`VirtualItemSnapshot`) | ListBox, ListBoxOption | Index-addressed sibling to `ListBox::virtualized`: `count` + `render_item(ix)`, no per-row `ItemMeta`; O(1) arrows/page/home/end; active descendant; controlled `selected` + `on_select` on Enter/Space/click | `uniform_list`, `UniformListScrollHandle`, `WpList` |

## Navigation

Area init binds splitter arrows/home/end/enter/escape (`WpSplitter`).

| Primitive | Path | Role | Key behaviours | Built on |
|---|---|---|---|---|
| `Tabs` | `navigation::tabs` (`Tab`, `Activation`) | TabList, Tab, TabPanel | Arrows/home/end rove; auto or manual activation; vertical; `slot` interleaves headings/spacers/dividers that arrows and selection skip; indicator glides between tabs (`gliding`; on when themed, off under `.unstyled()` unless set) | `Controlled`, `RovingFocus`, `WpRoving`, `slide` |
| `Accordion` | `navigation::accordion` (`AccordionItem`) | Button, Region, Group | Single/multiple, collapsible; arrows/home/end between headers | `Controlled`, `RovingFocus`, `motion::{drive, reveal}` (`Presence`) |
| `Collapsible` | `navigation::collapsible` | Group, Button, Region | Space/Enter toggles open; disabled | `Controlled`, `keyed` |
| `Toolbar` | `navigation::toolbar` (`ToolbarItem`) | Toolbar, Button, Splitter | One tab stop; arrows rove; separators; vertical | `RovingFocus`, `WpRoving` |
| `NavigationMenu` | `navigation::navigation_menu` (`NavItem`, `NavState`) | Navigation, List, Link, Button | Hover/arrow opens content panel; delay; roving triggers | `RovingFocus`, `Popup`, `Intent`, `Hovering`, `Controlled` |
| `Breadcrumbs` | `navigation::breadcrumbs` | Navigation, List, ListItem, Link | Arrow rove between links; `on_navigate` | `RovingFocus` |
| `Separator` | `navigation::separator` | Splitter (decorative: GenericContainer) | Horizontal/vertical rule; decorative hides from a11y | `a11y::node` |
| `Avatar` | `navigation::avatar` (`AvatarSize`, `AvatarShape`) | Image | Image with initials fallback and hue from name | `a11y::node` |
| `AspectRatio` | `navigation::aspect_ratio` | GenericContainer | Fixed width:height box for content | `a11y::node` |
| `ScrollArea` | `navigation::scroll_area` (`ScrollbarVisibility`, `ScrollAxes`) | ScrollView, ScrollBar | Overlay scrollbars; thumb drag; auto-hide timer | `DragSession`, `scrub`, `keyed` |
| `Resizable` | `navigation::resizable` (`Panel`, `Limits`, `Resizing`) | Group, Splitter | Arrows/page/home/end resize; Enter collapses; drag handles | `Controlled`, `DragSession`, `scrub_with_end`, `WpSplitter` |
| `Progress` | `navigation::progress` (`Sweep`) | ProgressIndicator | Determinate value or indeterminate sweep | `keyed` |
| `Meter` | `navigation::meter` (`MeterStatus`, `Thresholds`) | Meter | Value with low/high/optimum status colours | `a11y::range` |
| `DropZone` | `navigation::drop_zone` (`DropState`) | Group, Button | File/data drop target; `accept`; `on_activate` on press | `keyed` |

## Area helpers

Only helpers used by a single area stay in its `support.rs`; anything a second area needs lives in `foundation/` or `text/` above.

| Area | Notable pub items in `support.rs` |
|---|---|
| `controls::support` | `ControlSize`, `RenderFn`, `render_fn`, `focusable`, `by_enter`, `Choice`, `roving`, `roving_handle`, `ordered`, `select_to`, `arrow` |
| `overlays::support` | `Content`, `TriggerFn`, `trigger_fn`, `content_fn`, `open_state`, `closer`, `tooltip_group`, `surface`, `card`, `modal_surface`, `Tone`, `button`, `arrow`, `shortcut_text`, `aria_shortcut` |
| `collections::support` | `part`, `typed`, `keep_focus` (re-export of `focus::keep_focus`), `highlighted`, `Slice`, `Subset`, `first_open`, `last_open`, `SetIndex`, `RankCache`, `KeySelection`, `selectable`, `ordered`, `same_keys` |
| `navigation::support` | `Render`, `render_fn` |

## Testing

| Item | What it gives |
|---|---|
| `test_support` (feature `test-support`) | `harness`, `mount`, `RenderCounter`, `mark`, `press`, `hover`, `keys`, `tap`, `release`, `type_text`, `advance`, `activate`, `redraw`, `shown`, `focused_in` |
| `tests/common` | the same harness written against the public API, for the integration suites below |
| `tests/layering.rs` | nested layers unwind one Escape at a time; selects, menus, tooltips and popovers inside dialogs and sheets |
| `tests/focus.rs` | focus return per `Why`, dead openers, the trap across nested layers, one tab stop per roving group, modality |
| `tests/text_ime.rs` | composition blocks Enter and Escape in combobox, palette and search; blur commits; Hangul undo |
| `tests/multi_window.rs` | per-window stacks, themes, toasts and tooltip grace; pruning on close; `WindowUi::adopt`, `release`, owner close; blur between an owner and its surface window keeps a menu open, a third window closes it |
| `tests/host_seam.rs` | a recording `OverlayHost` drives every overlay with no `deferred` element; `WindowUi::escape` still dismisses; a `WindowedHost` (real second window, `tests/common/windowed.rs`) proves cross-window focus take/trap/return, outside presses in both windows and unmount cleanup |
| `tests/hot_path.rs` | content painted in the opening frame; zero renders across an idle hour; 10,000-row virtualized list; fifty closed tooltips and context menus create no keyed state or tab stops, and a closed tooltip or menu drops back to zero |
| `tests/composition.rs` | `.unstyled().render(..)` keeps roles, keys and focus; part closures add children; `Button`/`IconButton` as triggers |
