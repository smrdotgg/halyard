//! Halyard's own line icons, on a 24-point grid in the text colour.

use rune::Icon;

macro_rules! icons {
    ($($id:ident $name:literal $body:literal)*) => {$(
        pub static $id: Icon = Icon {
            name: concat!("halyard-", $name),
            view: 24.0,
            body: concat!(r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"#, $body, "</g>"),
        };
    )*};
}

icons! {
    SEARCH "search" r#"<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5L20.5 20.5"/>"#
    NEW "new" r#"<path d="M20 13v5a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 18V7a2.5 2.5 0 0 1 2.5-2.5H11"/><path d="M10 14l.6-3L18.3 3.3a1.7 1.7 0 0 1 2.4 2.4L13 13.4z"/>"#
    PLUS "plus" r#"<path d="M12 5v14M5 12h14"/>"#
    CLOSE "close" r#"<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>"#
    CHECK "check" r#"<path d="M5 12.8l4.4 4.4L19 7.3"/>"#
    CLOCK "clock" r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.2V12l3.2 2"/>"#
    PIN "pin" r#"<path d="M8.5 3.5h7l-1 6 3 3.5h-11l3-3.5z"/><path d="M12 13v7.5"/>"#
    DOWN "down" r#"<path d="M6 9.5l6 6 6-6"/>"#
    RIGHT "right" r#"<path d="M9.5 6l6 6-6 6"/>"#
    ARROW_DOWN "arrow-down" r#"<path d="M12 5v14M6 13l6 6 6-6"/>"#
    SEND "send" r#"<path d="M12 19.5V5M5.8 11.2L12 5l6.2 6.2"/>"#
    STOP "stop" r#"<rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor"/>"#
    CLIP "clip" r#"<path d="M19.5 11.8l-7.6 7.6a4.8 4.8 0 0 1-6.8-6.8l8-8a3.2 3.2 0 0 1 4.6 4.6l-8 8a1.6 1.6 0 0 1-2.3-2.3l7.2-7.2"/>"#
    TERMINAL "terminal" r#"<rect x="3" y="4.5" width="18" height="15" rx="2.5"/><path d="M7 9.5l3 2.7-3 2.7M12.5 15H17"/>"#
    PANEL "panel" r#"<rect x="3" y="4.5" width="18" height="15" rx="2.5"/><path d="M14.5 4.5v15"/>"#
    BRANCH "branch" r#"<circle cx="7" cy="5.5" r="2"/><circle cx="7" cy="18.5" r="2"/><circle cx="17" cy="8.5" r="2"/><path d="M7 7.5v9M17 10.5c0 3.5-10 2-10 6"/>"#
    COMMIT "commit" r#"<circle cx="12" cy="12" r="3.2"/><path d="M12 3v5.8M12 15.2V21"/>"#
    FOLDER "folder" r#"<path d="M3 7.5A2 2 0 0 1 5 5.5h4l2 2.5h8a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#
    TREE "tree" r#"<rect x="3.5" y="3.5" width="7" height="5" rx="1.2"/><rect x="13.5" y="9.5" width="7" height="5" rx="1.2"/><rect x="13.5" y="16" width="7" height="5" rx="1.2"/><path d="M7 8.5v10h6.5M7 12h6.5"/>"#
    FILE "file" r#"<path d="M13.5 3.5H7a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9z"/><path d="M13.5 3.5V9H19"/>"#
    PENCIL "pencil" r#"<path d="M4.5 19.5l1-4.2L16.3 4.5a2.2 2.2 0 0 1 3.2 3.2L8.7 18.5z"/><path d="M14 7l3 3"/>"#
    GLOBE "globe" r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c3 3 3 14 0 17M12 3.5c-3 3-3 14 0 17"/>"#
    THOUGHT "thought" r#"<path d="M9 18h6M10 21h4"/><path d="M8.5 15a6.3 6.3 0 1 1 7 0v0H8.5z"/>"#
    WRENCH "wrench" r#"<path d="M14.5 6.5a4 4 0 0 1 5-1l-2.8 2.8 1.5 1.5L21 7a4 4 0 0 1-5.6 5L8 19.4a2 2 0 0 1-2.8-2.8L12.6 9a4 4 0 0 1 1.9-2.5z"/>"#
    AGENT "agent" r#"<rect x="4.5" y="8" width="15" height="11" rx="3"/><path d="M12 8V4.5M9 13v1.5M15 13v1.5"/>"#
    LIST "list" r#"<path d="M9.5 6.5H20M9.5 12H20M9.5 17.5H20"/><path d="M4 6.5h1.5M4 12h1.5M4 17.5h1.5"/>"#
    GEAR "gear" r#"<path d="M4 7.5h8M18 7.5h2M4 16.5h2M12 16.5h8"/><circle cx="15" cy="7.5" r="2.6"/><circle cx="9" cy="16.5" r="2.6"/>"#
    SHIELD "shield" r#"<path d="M12 3.5l7 2.5v5.5c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6z"/>"#
    ALERT "alert" r#"<path d="M12 4.5L3 19.5h18z"/><path d="M12 10.5v4M12 17h.01"/>"#
    COPY "copy" r#"<rect x="8.5" y="8.5" width="11.5" height="11.5" rx="2"/><path d="M15.5 5.5a2 2 0 0 0-2-2h-8a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2"/>"#
    UNDO "undo" r#"<path d="M8.5 13.5L4 9l4.5-4.5"/><path d="M4 9h10a5.5 5.5 0 0 1 0 11h-3"/>"#
    TRASH "trash" r#"<path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l.8 12a1.5 1.5 0 0 0 1.5 1.5h6.4a1.5 1.5 0 0 0 1.5-1.5l.8-12"/>"#
    SERVER "server" r#"<rect x="3.5" y="4.5" width="17" height="6.5" rx="1.8"/><rect x="3.5" y="13" width="17" height="6.5" rx="1.8"/><path d="M7.5 7.8h.01M7.5 16.3h.01"/>"#
    QUEUE "queue" r#"<path d="M4 6h16M4 11h16M4 16h8"/><path d="M15.5 17.5l2.2 2.2 3.8-4"/>"#
    STEER "steer" r#"<path d="M5 19v-6a5 5 0 0 1 5-5h9.5"/><path d="M15 3.5L19.5 8 15 12.5"/>"#
    HALYARD "mark" r#"<path d="M6 21V3"/><path d="M6 4.5l12.5 3.7L6 12z" fill="currentColor"/><path d="M6 14.5l7.5 2.2L6 19"/>"#
}
