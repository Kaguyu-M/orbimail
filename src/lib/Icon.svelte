<script lang="ts" module>
  // Original icon set (shared with Orbiterm, 24x24 grid). Colourful like a classic
  // Windows toolbar, but not copied from any other product.
  const S = 'stroke-linecap="round" stroke-linejoin="round"';
  export const ICONS: Record<string, string> = {
    tools: `<path d="M14.5 3.5a4.5 4.5 0 0 0-4.2 6.1L3.6 16.3a1.8 1.8 0 0 0 2.6 2.6l6.7-6.7a4.5 4.5 0 0 0 6.1-4.2l-2.6 2.6-2.4-.6-.6-2.4z" fill="#8a7a5c" stroke="#62553b" stroke-width="1"/><path d="M15 15l5 5" stroke="#b9763a" stroke-width="3" ${S}/>`,
    sessions: `<path d="M12 2.5l2.8 5.8 6.2.9-4.5 4.4 1.1 6.2L12 16.9l-5.6 2.9 1.1-6.2L3 9.2l6.2-.9z" fill="#d9a35f" stroke="#9c6f3e" stroke-width="1" ${S}/>`,
    view: `<rect x="2.5" y="4" width="19" height="16" rx="1.5" fill="#fff" stroke="#58402b" stroke-width="1.4"/><rect x="2.5" y="4" width="19" height="4" fill="#58402b"/><rect x="4.5" y="10" width="6" height="8" fill="#dcc09a"/><path d="M12.5 11h7M12.5 14h7M12.5 17h5" stroke="#8a7a5c" stroke-width="1.3"/>`,
    palette: `<path d="M12 2.5a9.5 9.5 0 1 0 0 19c1.4 0 2-.9 1.6-2-.5-1.3.3-2.5 1.7-2.5h2.2a4 4 0 0 0 4-4.3C21.2 7 17.2 2.5 12 2.5z" fill="#e8d6b4" stroke="#9c6f3e" stroke-width="1.2"/><circle cx="7.2" cy="11" r="1.6" fill="#c0583f"/><circle cx="9.5" cy="6.8" r="1.6" fill="#d9a35f"/><circle cx="14.5" cy="6.6" r="1.6" fill="#8f9a5c"/><circle cx="18" cy="10" r="1.6" fill="#7f95a8"/>`,
    settings: `<path d="M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z" fill="#fff"/><path d="M10.4 2.5h3.2l.5 2.6 1.9.8 2.2-1.5 2.3 2.3-1.5 2.2.8 1.9 2.6.5v3.2l-2.6.5-.8 1.9 1.5 2.2-2.3 2.3-2.2-1.5-1.9.8-.5 2.6h-3.2l-.5-2.6-1.9-.8-2.2 1.5-2.3-2.3 1.5-2.2-.8-1.9-2.6-.5v-3.2l2.6-.5.8-1.9-1.5-2.2 2.3-2.3 2.2 1.5 1.9-.8z" fill="#8a7a5c" stroke="#62553b" stroke-width=".8"/><circle cx="12" cy="12" r="3" fill="#f3ede0"/>`,
    help: `<circle cx="12" cy="12" r="9.5" fill="#9c6f3e"/><path d="M9.3 9.3a2.8 2.8 0 1 1 3.9 2.6c-.8.4-1.2 1-1.2 1.9v.6" stroke="#fff" stroke-width="2" fill="none" ${S}/><circle cx="12" cy="17.6" r="1.2" fill="#fff"/>`,
    exit: `<path d="M7.5 5.8a8 8 0 1 0 9 0" stroke="#a8432f" stroke-width="2.4" fill="none" ${S}/><path d="M12 2.5v9" stroke="#a8432f" stroke-width="2.4" ${S}/>`,
    terminal: `<rect x="2" y="3.5" width="20" height="17" rx="1.5" fill="#28251f"/><rect x="2" y="3.5" width="20" height="3" rx="1.5" fill="#4a4030"/><path d="M5.5 10l3 2.5-3 2.5M10.5 16h6" stroke="#b3ba82" stroke-width="1.8" fill="none" ${S}/>`,
    browser: `<circle cx="12" cy="12" r="9.5" fill="#b9854a"/><path d="M2.5 12h19M12 2.5c3 3 3 16 0 19M12 2.5c-3 3-3 16 0 19M4.5 7h15M4.5 17h15" stroke="#f3ede0" stroke-width="1.1" fill="none"/>`,
    folder: `<path d="M2.5 6.5a1.5 1.5 0 0 1 1.5-1.5h5l2 2h9a1.5 1.5 0 0 1 1.5 1.5v10a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5z" fill="#e2b26e" stroke="#9c6f3e" stroke-width="1"/>`,
    folder_open: `<path d="M2.5 6.5A1.5 1.5 0 0 1 4 5h5l2 2h8a1.5 1.5 0 0 1 1.5 1.5V10H6.5L3 19z" fill="#c48a4a"/><path d="M6 10h16l-3.5 9.5H3z" fill="#ecc58a" stroke="#9c6f3e" stroke-width="1" ${S}/>`,
    file: `<path d="M5.5 2.5h9l4 4v15h-13z" fill="#fff" stroke="#8a7a5c" stroke-width="1.2" ${S}/><path d="M14.5 2.5v4h4" fill="none" stroke="#8a7a5c" stroke-width="1.2"/><path d="M8 11h8M8 14h8M8 17h5" stroke="#b3a688" stroke-width="1.1"/>`,
    link: `<path d="M10 14l4-4M8.5 11.5l-2 2a2.8 2.8 0 0 0 4 4l2-2M15.5 12.5l2-2a2.8 2.8 0 0 0-4-4l-2 2" stroke="#9c6f3e" stroke-width="1.8" fill="none" ${S}/>`,
    home: `<path d="M3 11.5L12 4l9 7.5" stroke="#58402b" stroke-width="1.8" fill="none" ${S}/><path d="M5.5 10v10h13V10" fill="#fff" stroke="#58402b" stroke-width="1.5"/><rect x="10" y="14" width="4" height="6" fill="#b9763a"/>`,
    plus: `<path d="M12 5v14M5 12h14" stroke="currentColor" stroke-width="2" ${S}/>`,
    back: `<path d="M15 5l-7 7 7 7" stroke="currentColor" stroke-width="2.2" fill="none" ${S}/>`,
    forward: `<path d="M9 5l7 7-7 7" stroke="currentColor" stroke-width="2.2" fill="none" ${S}/>`,
    close: `<path d="M6.5 6.5l11 11M17.5 6.5l-11 11" stroke="currentColor" stroke-width="2" ${S}/>`,
    refresh: `<path d="M19 12a7 7 0 1 1-2.1-5" stroke="#696b4d" stroke-width="2" fill="none" ${S}/><path d="M17.5 3.5v4h-4" stroke="#696b4d" stroke-width="2" fill="none" ${S}/>`,
    up: `<path d="M12 19V6M6.5 11.5L12 6l5.5 5.5" stroke="#9c6f3e" stroke-width="2" fill="none" ${S}/>`,
    upload: `<path d="M12 16V5M7.5 9.5L12 5l4.5 4.5" stroke="#696b4d" stroke-width="2" fill="none" ${S}/><path d="M4 15v4.5h16V15" stroke="#62553b" stroke-width="1.8" fill="none" ${S}/>`,
    download: `<path d="M12 4v11M7.5 10.5L12 15l4.5-4.5" stroke="#9c6f3e" stroke-width="2" fill="none" ${S}/><path d="M4 15v4.5h16V15" stroke="#62553b" stroke-width="1.8" fill="none" ${S}/>`,
    save: `<path d="M4 4.5A1.5 1.5 0 0 1 5.5 3h11l3.5 3.5v12A1.5 1.5 0 0 1 18.5 20h-13A1.5 1.5 0 0 1 4 18.5z" fill="#e2b26e" stroke="#9c6f3e" stroke-width="1"/><rect x="7.5" y="3.5" width="8" height="5" rx=".6" fill="#f8f4ea" stroke="#9c6f3e" stroke-width=".8"/><rect x="7" y="12" width="10" height="6.5" rx=".8" fill="#62553b"/>`,
    newfolder: `<path d="M2.5 6.5a1.5 1.5 0 0 1 1.5-1.5h5l2 2h9a1.5 1.5 0 0 1 1.5 1.5v10a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5z" fill="#e2b26e" stroke="#9c6f3e" stroke-width="1"/><path d="M12 10.5v6M9 13.5h6" stroke="#696b4d" stroke-width="2" ${S}/>`,
    search: `<circle cx="10.5" cy="10.5" r="6" stroke="#58402b" stroke-width="2" fill="#f8f4ea"/><path d="M15 15l5.5 5.5" stroke="#58402b" stroke-width="2.4" ${S}/>`,
    edit: `<path d="M4 20l1-4.5L15.5 5l3.5 3.5L8.5 19z" fill="#d9a35f" stroke="#9c6f2f" stroke-width="1" ${S}/><path d="M4 20l1-4.5 3.5 3.5z" fill="#62553b"/>`,
    trash: `<path d="M5 7h14l-1.2 13.5H6.2z" fill="#e3d8c2" stroke="#62553b" stroke-width="1.2" ${S}/><path d="M3.5 7h17M9.5 7V4.5h5V7M10 10.5v7M14 10.5v7" stroke="#62553b" stroke-width="1.4" fill="none" ${S}/>`,
    copy: `<rect x="8" y="8" width="12" height="12" rx="1.5" fill="#fff" stroke="#58402b" stroke-width="1.4"/><path d="M16 8V5.5A1.5 1.5 0 0 0 14.5 4h-9A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16H8" fill="none" stroke="#58402b" stroke-width="1.4"/>`,
    play: `<path d="M7 4.5l12 7.5-12 7.5z" fill="#696b4d" stroke="#4d4f37" stroke-width="1" ${S}/>`,
    stop: `<rect x="6" y="6" width="12" height="12" rx="1.5" fill="#62553b"/>`,
    web: `<rect x="2.5" y="4" width="19" height="16" rx="1.5" fill="#fff" stroke="#b9854a" stroke-width="1.4"/><rect x="2.5" y="4" width="19" height="3.5" fill="#b9854a"/><path d="M6 12l-2 2 2 2M18 12l2 2-2 2M13.5 10.5l-3 7" stroke="#b9854a" stroke-width="1.5" fill="none" ${S}/>`,
    keyboard: `<rect x="2" y="6" width="20" height="12" rx="1.5" fill="#f3ede0" stroke="#62553b" stroke-width="1.2"/><path d="M5 9.5h1M8 9.5h1M11 9.5h1M14 9.5h1M17 9.5h2M5 12.5h2M9 12.5h1M12 12.5h1M15 12.5h1M18 12.5h1M7 15.5h10" stroke="#62553b" stroke-width="1.5" ${S}/>`,
    key: `<circle cx="7.5" cy="12" r="4.5" fill="#d9a35f" stroke="#9c6f2f" stroke-width="1"/><circle cx="6.5" cy="12" r="1.3" fill="#fff"/><path d="M12 12h9.5v3M18.5 12v2.5" stroke="#9c6f2f" stroke-width="2" fill="none" ${S}/>`,
    star: `<path d="M12 2.5l2.8 5.8 6.2.9-4.5 4.4 1.1 6.2L12 16.9l-5.6 2.9 1.1-6.2L3 9.2l6.2-.9z" fill="#d9a35f" stroke="#9c6f3e" stroke-width="1" ${S}/>`,
    lock: `<rect x="5" y="10.5" width="14" height="10" rx="1.5" fill="#d9a35f" stroke="#9c6f2f" stroke-width="1"/><path d="M8 10.5V8a4 4 0 0 1 8 0v2.5" stroke="#62553b" stroke-width="2" fill="none"/>`,
    info: `<circle cx="12" cy="12" r="9.5" fill="#9c6f3e"/><path d="M12 11v6" stroke="#fff" stroke-width="2.2" ${S}/><circle cx="12" cy="7.5" r="1.3" fill="#fff"/>`,
    warning: `<path d="M12 3l10 18H2z" fill="#d9a35f" stroke="#9c6f2f" stroke-width="1" ${S}/><path d="M12 9.5v5" stroke="#28251f" stroke-width="2" ${S}/><circle cx="12" cy="17.5" r="1.1" fill="#28251f"/>`,
    clock: `<circle cx="12" cy="12" r="9" fill="#fff" stroke="#58402b" stroke-width="1.6"/><path d="M12 7v5l3.5 2" stroke="#58402b" stroke-width="1.8" fill="none" ${S}/>`,
    chevron: `<path d="M9 6l6 6-6 6" stroke="currentColor" stroke-width="2" fill="none" ${S}/>`,
    caret: `<path d="M7 10l5 5 5-5z" fill="currentColor"/>`,
    mail: `<rect x="2.5" y="5" width="19" height="14" rx="1.8" fill="#f3ede0" stroke="#58402b" stroke-width="1.4"/><path d="M3.5 6.5L12 13l8.5-6.5" stroke="#9c6f3e" stroke-width="1.5" fill="none" ${S}/>`,
    mail_open: `<path d="M2.5 10L12 3.5 21.5 10v9.2a1.3 1.3 0 0 1-1.3 1.3H3.8a1.3 1.3 0 0 1-1.3-1.3z" fill="#dcc09a" stroke="#58402b" stroke-width="1.4" ${S}/><path d="M6 6.5h12v7l-6 4-6-4z" fill="#fff" stroke="#8a7a5c" stroke-width="1"/><path d="M8 9h8M8 11.5h6" stroke="#b3a688" stroke-width="1.1"/><path d="M3 11l9 6 9-6" stroke="#9c6f3e" stroke-width="1.4" fill="none" ${S}/>`,
    compose: `<rect x="2" y="5.5" width="15.5" height="12" rx="1.6" fill="#f3ede0" stroke="#58402b" stroke-width="1.4"/><path d="M3 7l6.8 5.2L16.5 7" stroke="#9c6f3e" stroke-width="1.4" fill="none" ${S}/><path d="M11 20l.8-3.4 7-7 2.6 2.6-7 7z" fill="#d9a35f" stroke="#62553b" stroke-width="1" ${S}/>`,
    inbox: `<path d="M3 13l3-8.5h12L21 13v6.5H3z" fill="#e3d8c2" stroke="#62553b" stroke-width="1.3" ${S}/><path d="M3 13h5.5c.4 2 1.6 3 3.5 3s3.1-1 3.5-3H21" stroke="#62553b" stroke-width="1.3" fill="none" ${S}/><path d="M12 5.5v6M9.5 9l2.5 2.5L14.5 9" stroke="#9c6f3e" stroke-width="1.7" fill="none" ${S}/>`,
    send: `<path d="M2.5 11.5L21.5 3l-6 18-3.7-7.3z" fill="#e2b26e" stroke="#9c6f3e" stroke-width="1.2" ${S}/><path d="M21.5 3l-9.7 10.7" stroke="#9c6f3e" stroke-width="1.2"/>`,
    outbox: `<path d="M3 13l3-8.5h12L21 13v6.5H3z" fill="#e3d8c2" stroke="#62553b" stroke-width="1.3" ${S}/><path d="M3 13h5.5c.4 2 1.6 3 3.5 3s3.1-1 3.5-3H21" stroke="#62553b" stroke-width="1.3" fill="none" ${S}/><path d="M12 11.5v-6M9.5 8L12 5.5 14.5 8" stroke="#696b4d" stroke-width="1.7" fill="none" ${S}/>`,
    draft: `<path d="M5 2.5h9l4 4v15H5z" fill="#fff" stroke="#8a7a5c" stroke-width="1.2" ${S}/><path d="M7.5 9h6M7.5 12h4" stroke="#b3a688" stroke-width="1.2"/><path d="M11 18.5l.7-3 6.5-6.5 2.3 2.3-6.5 6.5z" fill="#d9a35f" stroke="#62553b" stroke-width="1" ${S}/>`,
    archive: `<rect x="3" y="4" width="18" height="4.5" rx="1" fill="#b9854a" stroke="#62553b" stroke-width="1"/><path d="M4.5 8.5h15V20h-15z" fill="#e2b26e" stroke="#62553b" stroke-width="1"/><path d="M9.5 12h5" stroke="#62553b" stroke-width="1.8" ${S}/>`,
    junk: `<circle cx="12" cy="12" r="8.8" fill="#f3ede0" stroke="#a8432f" stroke-width="2"/><path d="M6 6l12 12" stroke="#a8432f" stroke-width="2"/>`,
    stack: `<path d="M12 3l9 4.5-9 4.5-9-4.5z" fill="#e2b26e" stroke="#9c6f3e" stroke-width="1" ${S}/><path d="M3 12l9 4.5 9-4.5M3 16l9 4.5 9-4.5" stroke="#62553b" stroke-width="1.5" fill="none" ${S}/>`,
    eye: `<path d="M2 12s3.6-6 10-6 10 6 10 6-3.6 6-10 6-10-6-10-6z" fill="#fff" stroke="#58402b" stroke-width="1.4"/><circle cx="12" cy="12" r="3" fill="#9c6f3e"/>`,
    pin: `<path d="M9 3h6l-.8 6 3.3 3.5h-11L9.8 9z" fill="#a8432f" stroke="#62553b" stroke-width="1" ${S}/><path d="M12 12.5V21" stroke="#62553b" stroke-width="1.6" ${S}/>`,
    news: `<path d="M3 4.5h14v15H5a2 2 0 0 1-2-2z" fill="#fff" stroke="#62553b" stroke-width="1.2" ${S}/><path d="M17 9h4v8.500a2 2 0 0 1-4 0z" fill="#e3d8c2" stroke="#62553b" stroke-width="1.2"/><rect x="5.5" y="7" width="5" height="4" fill="#9c6f3e"/><path d="M12.5 7.500h2.500M12.5 10.500h2.500M5.5 13.500h9.500M5.5 16.500h9.5" stroke="#b3a688" stroke-width="1.2"/>`,
    rss: `<rect x="3" y="3" width="18" height="18" rx="3" fill="#b9763a"/><circle cx="7.8" cy="16.2" r="1.6" fill="#fff"/><path d="M6.5 11a6.5 6.5 0 0 1 6.5 6.500M6.5 6.800A10.7 10.7 0 0 1 17.2 17.5" stroke="#fff" stroke-width="1.9" fill="none" ${S}/>`,
    reply: `<path d="M9.5 6L4 11.5 9.5 17M4.5 11.500H14a6 6 0 0 1 6 6v1" stroke="#9c6f3e" stroke-width="2" fill="none" ${S}/>`,
    reply_all: `<path d="M11.5 6L7 11.500l4.5 5.500M7.5 11.500H15a6 6 0 0 1 6 6v1" stroke="#9c6f3e" stroke-width="2" fill="none" ${S}/><path d="M6.5 6L2 11.5 6.5 17" stroke="#c48a4a" stroke-width="2" fill="none" ${S}/>`,
    forward_mail: `<path d="M14.5 6l5.5 5.5-5.5 5.500M19.5 11.500H10a6 6 0 0 0-6 6v1" stroke="#696b4d" stroke-width="2" fill="none" ${S}/>`,
    tag: `<path d="M3 4h8l10 9.5-7.5 7L3 11z" fill="#d9a35f" stroke="#9c6f3e" stroke-width="1.2" ${S}/><circle cx="7.5" cy="8" r="1.6" fill="#fff"/>`,
    mute: `<path d="M4 9.500h3.500L12 5.500v13l-4.5-4H4z" fill="#8a7a5c" stroke="#62553b" stroke-width="1" ${S}/><path d="M15.5 9.500l5 5M20.5 9.500l-5 5" stroke="#a8432f" stroke-width="1.8" ${S}/>`,
    bolt: `<path d="M13.5 2.500L5 13.500h6L9.5 21.5 19 10h-6z" fill="#d9a35f" stroke="#9c6f3e" stroke-width="1.2" ${S}/>`,
    rule: `<path d="M3 4.500h18l-7 8v6l-4 2v-8z" fill="#dcc09a" stroke="#62553b" stroke-width="1.3" ${S}/>`,
    chat: `<path d="M3 4.500h18v12H11l-5 4v-4H3z" fill="#696b4d" stroke="#4d4f37" stroke-width="1" ${S}/><path d="M7 8.500h10M7 12h7" stroke="#fff" stroke-width="1.5" ${S}/>`,
    ai: `<path d="M11 3l1.9 5.600L18.5 10.500l-5.6 1.900L11 18l-1.9-5.600L3.5 10.500l5.6-1.900z" fill="#d9a35f" stroke="#9c6f3e" stroke-width="1" ${S}/><path d="M18.5 14.500l.9 2.6 2.6.9-2.6.9-.9 2.6-.9-2.6-2.6-.9 2.6-.9z" fill="#696b4d"/>`,
    calendar: `<rect x="3" y="4.5" width="18" height="16" rx="1.5" fill="#fff" stroke="#58402b" stroke-width="1.4"/><path d="M3 6a1.5 1.5 0 0 1 1.5-1.500h15A1.5 1.5 0 0 1 21 6v3.500H3z" fill="#a8432f"/><path d="M7.5 2.500v4M16.5 2.500v4" stroke="#58402b" stroke-width="1.8" ${S}/><g fill="#8a7a5c"><rect x="6" y="12" width="2.5" height="2.2"/><rect x="10.7" y="12" width="2.5" height="2.2"/><rect x="15.5" y="12" width="2.5" height="2.2"/><rect x="6" y="16" width="2.5" height="2.2"/><rect x="10.7" y="16" width="2.5" height="2.2"/></g>`,
    contacts: `<rect x="4" y="3" width="16" height="18" rx="1.5" fill="#b9854a" stroke="#62553b" stroke-width="1.2"/><circle cx="12" cy="9.5" r="2.8" fill="#f3ede0"/><path d="M6.8 17.500c.5-3 2.5-4.3 5.2-4.300s4.7 1.3 5.2 4.300z" fill="#f3ede0"/><path d="M2.5 7.500h3M2.5 12h3M2.5 16.500h3" stroke="#62553b" stroke-width="1.5" ${S}/>`,
    person: `<circle cx="12" cy="8" r="4" fill="#b9854a" stroke="#62553b" stroke-width="1"/><path d="M4 20.500c.6-5 3.7-7 8-7s7.4 2 8 7z" fill="#696b4d" stroke="#4d4f37" stroke-width="1" ${S}/>`,
    people: `<circle cx="16" cy="8" r="3" fill="#d9a35f"/><path d="M11 19c.5-4 2.5-5.5 5-5.500s5 1.5 5.5 5.500z" fill="#8a7a5c"/><circle cx="8.5" cy="8.5" r="3.5" fill="#b9854a" stroke="#62553b" stroke-width=".8"/><path d="M2 20c.5-4.5 3-6.3 6.5-6.300S14.5 15.5 15 20z" fill="#696b4d" stroke="#4d4f37" stroke-width=".8"/>`,
    task: `<rect x="3.5" y="3.5" width="17" height="17" rx="2" fill="#fff" stroke="#58402b" stroke-width="1.4"/><path d="M7.5 12.500l3 3 6-7" stroke="#696b4d" stroke-width="2.3" fill="none" ${S}/>`,
    note: `<path d="M4 4h16v10.500L14.5 20H4z" fill="#ecc58a" stroke="#9c6f3e" stroke-width="1.2" ${S}/><path d="M14.5 20v-5.500H20" fill="#f3dcb4" stroke="#9c6f3e" stroke-width="1.2" ${S}/><path d="M7 8h10M7 11h7" stroke="#62553b" stroke-width="1.3" ${S}/>`,
    attach: `<path d="M18.5 11l-7 7a4.3 4.3 0 0 1-6-6l7.5-7.500a2.9 2.9 0 0 1 4 4L9.8 15.700a1.4 1.4 0 0 1-2-2l6.4-6.4" stroke="#62553b" stroke-width="1.7" fill="none" ${S}/>`,
    bell: `<path d="M6 16V11a6 6 0 0 1 12 0v5l2 2H4z" fill="#d9a35f" stroke="#9c6f3e" stroke-width="1.2" ${S}/><path d="M10 20a2 2 0 0 0 4 0" stroke="#62553b" stroke-width="1.5" fill="none" ${S}/>`,
    print: `<rect x="6.5" y="3" width="11" height="6" fill="#fff" stroke="#62553b" stroke-width="1.2"/><rect x="3" y="8.5" width="18" height="8.5" rx="1.5" fill="#8a7a5c" stroke="#62553b" stroke-width="1"/><rect x="6.5" y="13.5" width="11" height="7.5" fill="#fff" stroke="#62553b" stroke-width="1.2"/><path d="M8.5 16h7M8.5 18.500h5" stroke="#b3a688" stroke-width="1.1"/>`,
    shield: `<path d="M12 2.500l8 3v6c0 5-3.5 8.3-8 10-4.5-1.7-8-5-8-10v-6z" fill="#696b4d" stroke="#4d4f37" stroke-width="1" ${S}/><path d="M8.5 12l2.5 2.5 4.5-5" stroke="#fff" stroke-width="2" fill="none" ${S}/>`,
    briefcase: `<rect x="2.5" y="7.5" width="19" height="12.5" rx="1.6" fill="#9c6f3e" stroke="#58402b" stroke-width="1.1"/><path d="M8.5 7.500V5.200A1.2 1.2 0 0 1 9.7 4h4.600a1.2 1.2 0 0 1 1.2 1.200v2.3" stroke="#58402b" stroke-width="1.5" fill="none"/><path d="M2.5 12.500h19" stroke="#58402b" stroke-width="1.2"/><rect x="10.5" y="11" width="3" height="3" fill="#f3dcb4"/>`,
    sign: `<path d="M3 17c3-9 6-12 7.5-11S9 15 8 16s2-4.5 4-4-1 4 .5 4 2-2 3.5-2 .5 2 5 1.5" stroke="#58402b" stroke-width="1.7" fill="none" ${S}/><path d="M3 20.500h18" stroke="#b3a688" stroke-width="1.2"/>`,
    image: `<rect x="3" y="4.5" width="18" height="15" rx="1.5" fill="#fff" stroke="#58402b" stroke-width="1.3"/><circle cx="8" cy="9" r="1.7" fill="#d9a35f"/><path d="M4 18l5.5-6 3.5 3.5 3-3L20 17v1.500H4z" fill="#696b4d"/>`,
    phone: `<path d="M6 3.500h3.500l1.5 4.5-2.2 1.600a11 11 0 0 0 5.6 5.600L16 13l4.5 1.500V18a2.5 2.5 0 0 1-2.5 2.500C10.5 20.5 3.5 13.5 3.5 6A2.5 2.5 0 0 1 6 3.500z" fill="#8a7a5c" stroke="#62553b" stroke-width="1" ${S}/>`,
    place: `<path d="M12 2.500a6.5 6.5 0 0 1 6.5 6.500c0 4.5-6.5 12.5-6.5 12.500S5.5 13.5 5.5 9A6.5 6.5 0 0 1 12 2.500z" fill="#a8432f" stroke="#62553b" stroke-width="1"/><circle cx="12" cy="9" r="2.4" fill="#fff"/>`,
    repeat: `<path d="M5 9.500A7.5 7.5 0 0 1 18.5 8M18.5 4v4h-4M19 14.500A7.5 7.5 0 0 1 5.5 16M5.5 20v-4h4" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    filter: `<path d="M4 5.500h16L14 12.500v6l-4-2v-4z" stroke="currentColor" stroke-width="1.6" fill="none" ${S}/>`,
    sort: `<path d="M7 5v14M4 16l3 3 3-3M13 6.500h7M13 11.500h5M13 16.500h3" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    undo: `<path d="M8.5 5.500L4 10l4.5 4.500M4.5 10H14a5 5 0 0 1 0 10h-3" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    redo: `<path d="M15.5 5.500L20 10l-4.5 4.500M19.5 10H10a5 5 0 0 0 0 10h3" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    check: `<path d="M5 12.500l5 5L19.5 7" stroke="currentColor" stroke-width="2.4" fill="none" ${S}/>`,
    more: `<g fill="currentColor"><circle cx="5.5" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="18.5" cy="12" r="1.7"/></g>`,
    bold: `<text x="12" y="17.5" text-anchor="middle" font-size="16" font-family="Georgia,serif" fill="currentColor" font-weight="700">B</text>`,
    italic: `<text x="12" y="17.5" text-anchor="middle" font-size="16" font-family="Georgia,serif" fill="currentColor" font-style="italic">I</text>`,
    underline: `<text x="12" y="17.5" text-anchor="middle" font-size="16" font-family="Georgia,serif" fill="currentColor" text-decoration="underline">U</text>`,
    strike: `<text x="12" y="17.5" text-anchor="middle" font-size="16" font-family="Georgia,serif" fill="currentColor" text-decoration="line-through">S</text>`,
    ul: `<g fill="currentColor"><circle cx="5" cy="6.5" r="1.5"/><circle cx="5" cy="12" r="1.5"/><circle cx="5" cy="17.5" r="1.5"/></g><path d="M9.5 6.500H20M9.5 12H20M9.5 17.500H20" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    ol: `<g font-size="7.5" font-family="Arial" fill="currentColor"><text x="2.5" y="9">1</text><text x="2.5" y="15">2</text><text x="2.5" y="21">3</text></g><path d="M9.5 6.500H20M9.5 12H20M9.5 17.500H20" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    align_left: `<path d="M4 6h16M4 10h10M4 14h16M4 18h10" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    align_center: `<path d="M4 6h16M7 10h10M4 14h16M7 18h10" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    align_right: `<path d="M4 6h16M10 10h10M4 14h16M10 18h10" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    indent: `<path d="M4 5.500h16M11 10h9M11 14h9M4 18.500h16M4 9.500l3 2.5-3 2.5" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    outdent: `<path d="M4 5.500h16M11 10h9M11 14h9M4 18.500h16M7 9.500L4 12l3 2.5" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    quote: `<path d="M5 17V12.500C5 9 6.5 7.2 10 6.500v2.300C8.5 9.3 8 10.2 8 11.500h2V17zM13.5 17V12.500c0-3.5 1.5-5.3 5-6v2.300c-1.5.5-2 1.4-2 2.700h2V17z" fill="currentColor"/>`,
    color: `<text x="12" y="17.5" text-anchor="middle" font-size="16" font-family="Georgia,serif" fill="currentColor" font-weight="700" transform="translate(0 -2.5)">A</text><rect x="4.5" y="18.5" width="15" height="3" fill="#a8432f"/>`,
    marker: `<text x="12" y="17.5" text-anchor="middle" font-size="16" font-family="Georgia,serif" fill="currentColor" font-weight="700" transform="translate(0 -2.5)">A</text><rect x="4.5" y="18.5" width="15" height="3" fill="#e2b26e"/>`,
    eraser: `<path d="M5 15.500l8.5-9 5.5 5.5-7 7.500H8.500zM9.5 11l5.5 5.500M8 19.500h12" stroke="currentColor" stroke-width="1.6" fill="none" ${S}/>`,
    table: `<path d="M3.5 5h17v14h-17zM3.5 10h17M3.5 14.500h17M9.2 5v14M14.8 5v14" stroke="currentColor" stroke-width="1.5" fill="none" ${S}/>`,
    emoji: `<circle cx="12" cy="12" r="8.5" stroke="currentColor" stroke-width="1.6" fill="none"/><g fill="currentColor"><circle cx="9" cy="10" r="1.2"/><circle cx="15" cy="10" r="1.2"/></g><path d="M8 14.500c1 1.6 2.3 2.3 4 2.300s3-.7 4-2.3" stroke="currentColor" stroke-width="1.6" fill="none" ${S}/>`,
    code: `<path d="M8.5 7L3.5 12l5 5M15.5 7l5 5-5 5" stroke="currentColor" stroke-width="1.8" fill="none" ${S}/>`,
    rule_line: `<path d="M4 12h16" stroke="currentColor" stroke-width="2.2" fill="none" ${S}/>`,
  };
  // Dark interface: dark inks become light so the icons stay readable on the
  // deep-brown chrome (strokes are lifted more than fills, which keep depth).
  const DARK_STROKE: Record<string, string> = {
    "#28251f": "#e3d8c2", "#58402b": "#d6a872", "#62553b": "#c2b393", "#4a4030": "#b3a688", "#33331f": "#b3ba82",
    "#4d4f37": "#a9b07a", "#5f6244": "#a9b07a", "#696b4d": "#a9b07a", "#7a6c50": "#c2b393", "#8a7a5c": "#c2b393", "#9c6f2f": "#d6a872",
  };
  const DARK_FILL: Record<string, string> = {
    "#28251f": "#4d4537", "#58402b": "#8a6440", "#62553b": "#8a7a5c", "#4a4030": "#7a6c50", "#33331f": "#5a5a3c",
    "#4d4f37": "#7d8159", "#5f6244": "#7d8159", "#7a6c50": "#a39478",
  };
  const darkCache = new Map<string, string>();
  export function darkIcon(name: string): string {
    let v = darkCache.get(name);
    if (v === undefined) {
      v = (ICONS[name] ?? ICONS.file).replace(/(fill|stroke)="(#[0-9a-fA-F]{6})"/g, (m, a: string, c: string) => {
        const r = (a === "fill" ? DARK_FILL : DARK_STROKE)[c.toLowerCase()];
        return r ? `${a}="${r}"` : m;
      });
      darkCache.set(name, v);
    }
    return v;
  }
</script>

<script lang="ts">
  import { theme } from "./theme.svelte";
  let { name, size = 16, title = "" }: { name: string; size?: number; title?: string } = $props();
</script>

<svg
  class="ico"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  aria-hidden={title ? undefined : "true"}
  role={title ? "img" : undefined}
  aria-label={title || undefined}
>{@html theme.dark ? darkIcon(name) : (ICONS[name] ?? ICONS.file)}</svg>

<style>
  .ico {
    flex: 0 0 auto;
    display: inline-block;
    vertical-align: middle;
  }
</style>
