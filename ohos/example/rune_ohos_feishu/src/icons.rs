//! Stroke icons for the Feishu client chrome (24x24 viewBox, currentColor).

use rune::Icon;

macro_rules! stroke_icon {
    ($name:ident, $body:expr) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 24.0,
            body: concat!(
                r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"##,
                $body,
                "</g>"
            ),
        };
    };
}

// ---- navigation / tabs ----
stroke_icon!(BACK, r##"<polyline points="15 18 9 12 15 6"/>"##);
stroke_icon!(CHEVRON, r##"<polyline points="9 6 15 12 9 18"/>"##);
stroke_icon!(TAB_CHAT, r##"<path d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"/>"##);
stroke_icon!(TAB_CHAT_FILL, r##"<path fill="currentColor" stroke="none" d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"/><circle cx="8.5" cy="11.5" r="1.3" fill="currentColor" stroke="none"/><circle cx="15.5" cy="11.5" r="1.3" fill="currentColor" stroke="none"/>"##);
stroke_icon!(TAB_CONTACTS, r##"<path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>"##);
stroke_icon!(TAB_CONTACTS_FILL, r##"<path fill="currentColor" stroke="none" d="M9 2a5 5 0 1 0 0 10A5 5 0 0 0 9 2zM9 14c-4.42 0-8 2.24-8 5v2h16v-2c0-2.76-3.58-5-8-5z"/><path fill="currentColor" stroke="none" d="M17.5 5a4 4 0 0 1 0 7.75V5zM18 14.2c2.9.8 5 2.7 5 4.8v2h-5v-2c0-1.8-.8-3.4-2.1-4.7.7-.1 1.4-.1 2.1-.1z"/>"##);
stroke_icon!(TAB_DISCOVER, r##"<circle cx="12" cy="12" r="10"/><polygon points="16.24 7.76 14.12 14.12 7.76 16.24 9.88 9.88 16.24 7.76"/>"##);
stroke_icon!(TAB_DISCOVER_FILL, r##"<circle fill="currentColor" stroke="none" cx="12" cy="12" r="10"/><polygon fill="#FFFFFF" stroke="none" points="16.24 7.76 14.12 14.12 7.76 16.24 9.88 9.88 16.24 7.76"/>"##);
stroke_icon!(TAB_ME, r##"<path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>"##);
stroke_icon!(TAB_ME_FILL, r##"<path fill="currentColor" stroke="none" d="M12 2a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM12 14c-4.42 0-8 2.24-8 5v2h16v-2c0-2.76-3.58-5-8-5z"/>"##);

// ---- header / actions ----
stroke_icon!(SEARCH, r##"<circle cx="11" cy="11" r="7"/><line x1="21" y1="21" x2="16.2" y2="16.2"/>"##);
stroke_icon!(PLUS, r##"<line x1="12" y1="4" x2="12" y2="20"/><line x1="4" y1="12" x2="20" y2="12"/>"##);
stroke_icon!(PLUS_CIRCLE, r##"<circle cx="12" cy="12" r="9.5"/><line x1="12" y1="7.5" x2="12" y2="16.5"/><line x1="7.5" y1="12" x2="16.5" y2="12"/>"##);
stroke_icon!(MORE, r##"<circle cx="5" cy="12" r="1.2" fill="currentColor"/><circle cx="12" cy="12" r="1.2" fill="currentColor"/><circle cx="19" cy="12" r="1.2" fill="currentColor"/>"##);
stroke_icon!(CLOSE, r##"<line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/>"##);
stroke_icon!(CHECK, r##"<polyline points="20 6 9 17 4 12"/>"##);
stroke_icon!(SETTINGS, r##"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>"##);
stroke_icon!(MUTE, r##"<path d="M13.73 21a2 2 0 0 1-3.46 0"/><path d="M18.63 13A17.89 17.89 0 0 1 18 8"/><path d="M6.26 6.26A5.86 5.86 0 0 0 6 8c0 7-3 9-3 9h14"/><path d="M18 8a6 6 0 0 0-9.33-5"/><line x1="1" y1="1" x2="23" y2="23"/>"##);

// ---- composer / plus panel ----
stroke_icon!(MIC, r##"<path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" y1="19" x2="12" y2="23"/><line x1="8" y1="23" x2="16" y2="23"/>"##);
stroke_icon!(SMILE, r##"<circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2"/><line x1="9" y1="9" x2="9.01" y2="9"/><line x1="15" y1="9" x2="15.01" y2="9"/>"##);
stroke_icon!(IMAGE, r##"<rect x="3" y="3" width="18" height="18" rx="2" ry="2"/><circle cx="8.5" cy="8.5" r="1.5"/><polyline points="21 15 16 10 5 21"/>"##);
stroke_icon!(CAMERA, r##"<path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z"/><circle cx="12" cy="13" r="4"/>"##);
stroke_icon!(VIDEO, r##"<polygon points="23 7 16 12 23 17 23 7"/><rect x="1" y="5" width="15" height="14" rx="2" ry="2"/>"##);
stroke_icon!(LOCATION, r##"<path d="M21 10c0 7-9 13-9 13s-9-6-9-13a9 9 0 0 1 18 0z"/><circle cx="12" cy="10" r="3"/>"##);
stroke_icon!(RED_PACKET, r##"<rect x="4" y="2" width="16" height="20" rx="3"/><path d="M4 9c5 3 11 3 16 0"/><circle cx="12" cy="10.5" r="1.6"/>"##);
stroke_icon!(TRANSFER, r##"<polyline points="17 1 21 5 17 9"/><path d="M3 11V9a4 4 0 0 1 4-4h14"/><polyline points="7 23 3 19 7 15"/><path d="M21 13v2a4 4 0 0 1-4 4H3"/>"##);
stroke_icon!(STAR, r##"<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>"##);

// ---- contacts / discover / me ----
stroke_icon!(USER_PLUS, r##"<path d="M16 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="8.5" cy="7" r="4"/><line x1="20" y1="8" x2="20" y2="14"/><line x1="23" y1="11" x2="17" y2="11"/>"##);
stroke_icon!(CHAT, r##"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>"##);
stroke_icon!(USERS, r##"<path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>"##);
stroke_icon!(TAG, r##"<path d="M20.59 13.41l-7.17 7.17a2 2 0 0 1-2.83 0L2 12V2h10l8.59 8.59a2 2 0 0 1 0 2.82z"/><line x1="7" y1="7" x2="7.01" y2="7"/>"##);
stroke_icon!(OFFICIAL, r##"<rect x="3" y="4" width="18" height="16" rx="2"/><line x1="7" y1="9" x2="17" y2="9"/><line x1="7" y1="13" x2="17" y2="13"/><line x1="7" y1="17" x2="13" y2="17"/>"##);
stroke_icon!(PLAY, r##"<polygon points="6 3 20 12 6 21 6 3"/>"##);
stroke_icon!(SCAN, r##"<polyline points="4 8 4 4 8 4"/><polyline points="16 4 20 4 20 8"/><polyline points="20 16 20 20 16 20"/><polyline points="8 20 4 20 4 16"/><line x1="4" y1="12" x2="20" y2="12"/>"##);
stroke_icon!(SHAKE, r##"<rect x="7" y="2" width="10" height="20" rx="2"/><path d="M4 7c-1 1.5-1 3.5 0 5"/><path d="M20 7c1 1.5 1 3.5 0 5"/>"##);
stroke_icon!(EYE, r##"<path d="M1 12s4-7 11-7 11 7 11 7-4 7-11 7S1 12 1 12z"/><circle cx="12" cy="12" r="3"/>"##);
stroke_icon!(SHOPPING, r##"<path d="M6 2L3 6v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V6l-3-4z"/><line x1="3" y1="6" x2="21" y2="6"/><path d="M16 10a4 4 0 0 1-8 0"/>"##);
stroke_icon!(GAME, r##"<circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="16"/><line x1="8" y1="12" x2="16" y2="12"/>"##);
stroke_icon!(MINI, r##"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4"/>"##);
stroke_icon!(WALLET, r##"<rect x="1" y="4" width="22" height="16" rx="2" ry="2"/><line x1="1" y1="10" x2="23" y2="10"/>"##);
stroke_icon!(CARD, r##"<rect x="2" y="5" width="20" height="14" rx="2"/><line x1="2" y1="10" x2="22" y2="10"/><line x1="6" y1="15" x2="10" y2="15"/>"##);
stroke_icon!(MOMENTS, r##"<circle cx="12" cy="12" r="3"/><path d="M12 2v4M12 18v4M2 12h4M18 12h4M4.93 4.93l2.83 2.83M16.24 16.24l2.83 2.83M19.07 4.93l-2.83 2.83M7.76 16.24l-2.83 2.83"/>"##);
stroke_icon!(QR, r##"<rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/><rect x="3" y="14" width="7" height="7"/><line x1="14" y1="14" x2="21" y2="21"/><line x1="21" y1="14" x2="14" y2="21"/>"##);
stroke_icon!(SHIELD, r##"<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>"##);

// ---- Feishu additions ----
stroke_icon!(TAB_MSG, r##"<path d="M21 15a2 2 0 0 1-2 2H8l-4 4V6a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2z"/><line x1="7" y1="8.5" x2="17" y2="8.5"/><line x1="7" y1="12.5" x2="14" y2="12.5"/>"##);
stroke_icon!(TAB_MSG_FILL, r##"<path fill="currentColor" stroke="none" d="M21 15a2 2 0 0 1-2 2H8l-4 4V6a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2z"/><line x1="7" y1="8.5" x2="17" y2="8.5" stroke="#FFFFFF" stroke-width="1.8"/><line x1="7" y1="12.5" x2="14" y2="12.5" stroke="#FFFFFF" stroke-width="1.8"/>"##);
stroke_icon!(TAB_APPS, r##"<rect x="3" y="3" width="7.5" height="7.5" rx="1.8"/><rect x="13.5" y="3" width="7.5" height="7.5" rx="1.8"/><rect x="3" y="13.5" width="7.5" height="7.5" rx="1.8"/><rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.8"/>"##);
stroke_icon!(TAB_APPS_FILL, r##"<rect x="3" y="3" width="7.5" height="7.5" rx="1.8" fill="currentColor" stroke="none"/><rect x="13.5" y="3" width="7.5" height="7.5" rx="1.8" fill="currentColor" stroke="none"/><rect x="3" y="13.5" width="7.5" height="7.5" rx="1.8" fill="currentColor" stroke="none"/><rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.8" fill="currentColor" stroke="none"/>"##);
stroke_icon!(LOGO, r##"<path fill="currentColor" stroke="none" d="M3.2 5.1c-.5-.2-1 .4-.7.9l5.2 9.4c.2.3.5.5.9.6l4.3 1-1.6 3.5c-.3.6.5 1.1 1 .6l8.2-8.6c.5-.5.2-1.3-.5-1.4L3.2 5.1zm7.6 9.1l7.5-5.4-9 1.9 1.5 3.5z"/>"##);
stroke_icon!(CALENDAR, r##"<rect x="3" y="4.5" width="18" height="16" rx="2.5"/><line x1="3" y1="9.5" x2="21" y2="9.5"/><line x1="8" y1="2.5" x2="8" y2="6.5"/><line x1="16" y1="2.5" x2="16" y2="6.5"/>"##);
stroke_icon!(DOC, r##"<path d="M14 2.5H6.5a2 2 0 0 0-2 2v15a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V8z"/><polyline points="14 2.5 14 8 19.5 8"/><line x1="8" y1="13" x2="16" y2="13"/><line x1="8" y1="17" x2="13" y2="17"/>"##);
stroke_icon!(TASK, r##"<path d="M9 6h11"/><path d="M9 12h11"/><path d="M9 18h11"/><polyline points="3.5 6 5 7.5 7 5"/><polyline points="3.5 12 5 13.5 7 11"/><polyline points="3.5 18 5 19.5 7 17"/>"##);
stroke_icon!(MEETING, r##"<polygon points="23 7 16 12 23 17 23 7"/><rect x="1" y="5" width="15" height="14" rx="2" ry="2"/>"##);
stroke_icon!(MAIL, r##"<rect x="2.5" y="4.5" width="19" height="15" rx="2.5"/><polyline points="3 7 12 13 21 7"/>"##);
stroke_icon!(APPROVAL, r##"<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><polyline points="8 12.2 11 15.2 16.5 9.2"/>"##);
stroke_icon!(ATTENDANCE, r##"<circle cx="12" cy="12" r="9"/><polyline points="12 7 12 12 15.5 14"/>"##);
stroke_icon!(CLOUD, r##"<path d="M18 18.5H6.5a4.5 4.5 0 0 1-.8-8.9A6 6 0 0 1 17.3 8a4 4 0 0 1 .7 10.5z"/>"##);
stroke_icon!(TARGET, r##"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5"/><circle cx="12" cy="12" r="1.4" fill="currentColor"/>"##);
stroke_icon!(FILE, r##"<path d="M13.5 2.5H7a2 2 0 0 0-2 2v15a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><polyline points="13.5 2.5 13.5 8 19 8"/>"##);
stroke_icon!(CALL, r##"<path d="M22 16.9v3a2 2 0 0 1-2.2 2 19.8 19.8 0 0 1-8.6-3.1 19.5 19.5 0 0 1-6-6A19.8 19.8 0 0 1 2.1 4.2 2 2 0 0 1 4.1 2h3a2 2 0 0 1 2 1.7c.1 1 .4 1.9.7 2.8a2 2 0 0 1-.5 2.1L8 9.9a16 16 0 0 0 6 6l1.3-1.3a2 2 0 0 1 2.1-.5c.9.3 1.8.6 2.8.7A2 2 0 0 1 22 16.9z"/>"##);
stroke_icon!(BELL, r##"<path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.7 21a2 2 0 0 1-3.4 0"/>"##);
stroke_icon!(INFO, r##"<circle cx="12" cy="12" r="9.5"/><line x1="12" y1="11" x2="12" y2="16.5"/><line x1="12" y1="7.5" x2="12.01" y2="7.5"/>"##);
stroke_icon!(LOGOUT, r##"<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" y1="12" x2="9" y2="12"/>"##);
stroke_icon!(PIN, r##"<line x1="12" y1="17" x2="12" y2="22"/><path d="M9 3h6l-1 7 3 3H7l3-3-1-7z"/>"##);
stroke_icon!(ROBOT, r##"<rect x="4" y="8" width="16" height="12" rx="2.5"/><line x1="12" y1="4" x2="12" y2="8"/><circle cx="12" cy="3" r="1"/><circle cx="9" cy="14" r="1.1" fill="currentColor"/><circle cx="15" cy="14" r="1.1" fill="currentColor"/><line x1="9" y1="17.5" x2="15" y2="17.5"/>"##);
stroke_icon!(TABLE, r##"<rect x="3" y="4" width="18" height="16" rx="2"/><line x1="3" y1="9.5" x2="21" y2="9.5"/><line x1="3" y1="14.5" x2="21" y2="14.5"/><line x1="9" y1="4" x2="9" y2="20"/><line x1="15" y1="4" x2="15" y2="20"/>"##);
stroke_icon!(BOOK, r##"<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>"##);
stroke_icon!(CHART, r##"<line x1="18" y1="20" x2="18" y2="10"/><line x1="12" y1="20" x2="12" y2="4"/><line x1="6" y1="20" x2="6" y2="14"/>"##);
stroke_icon!(EXPENSE, r##"<rect x="3" y="5" width="18" height="14" rx="2.5"/><line x1="3" y1="10" x2="21" y2="10"/><line x1="7" y1="15" x2="11" y2="15"/>"##);
stroke_icon!(SURVEY, r##"<rect x="4" y="3.5" width="16" height="17" rx="2.5"/><line x1="8" y1="9" x2="16" y2="9"/><line x1="8" y1="13" x2="16" y2="13"/><line x1="8" y1="17" x2="12" y2="17"/>"##);
stroke_icon!(PENCIL, r##"<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>"##);
stroke_icon!(PHONE_IN, r##"<polyline points="16 2 16 8 22 8"/><line x1="23" y1="1" x2="16" y2="8"/><path d="M22 16.9v3a2 2 0 0 1-2.2 2 19.8 19.8 0 0 1-8.6-3.1 19.5 19.5 0 0 1-6-6A19.8 19.8 0 0 1 2.1 4.2 2 2 0 0 1 4.1 2h3a2 2 0 0 1 2 1.7c.1 1 .4 1.9.7 2.8a2 2 0 0 1-.5 2.1L8 9.9a16 16 0 0 0 6 6l1.3-1.3a2 2 0 0 1 2.1-.5c.9.3 1.8.6 2.8.7A2 2 0 0 1 22 16.9z"/>"##);
