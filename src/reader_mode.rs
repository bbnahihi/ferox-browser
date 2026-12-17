pub const READER_MODE_TOGGLE_SCRIPT: &str = r##"(() => {
    const HOST_ID = 'ferox-reader-host';
    const PREFS_KEY = 'ferox_reader_prefs';
    const IGNORE_SELECTOR = 'nav, header, footer, aside, script, style, noscript, iframe, form, [role="navigation"], [role="banner"], [aria-hidden="true"]';
    const PREFERRED_SELECTORS = ['article', 'main', '[role="main"]', '.post-content', '.article-body'];
    const STRIP_TAGS = new Set([
        'SCRIPT', 'IFRAME', 'OBJECT', 'EMBED', 'STYLE', 'LINK', 'NOSCRIPT',
        'FORM', 'NAV', 'ASIDE', 'HEADER', 'FOOTER', 'BUTTON', 'INPUT',
        'SELECT', 'TEXTAREA', 'SVG', 'CANVAS', 'VIDEO', 'AUDIO', 'TEMPLATE'
    ]);
    const KEEP_TAGS = new Set([
        'H1', 'H2', 'H3', 'H4', 'H5', 'H6',
        'P', 'UL', 'OL', 'LI', 'BLOCKQUOTE', 'PRE', 'CODE',
        'FIGURE', 'FIGCAPTION', 'IMG', 'A', 'STRONG', 'EM',
        'TABLE', 'THEAD', 'TBODY', 'TR', 'TH', 'TD', 'HR', 'BR'
    ]);
    const WIDTH_MAP = { narrow: 620, medium: 740, wide: 860 };

    function exitReaderMode() {
        const state = window.__feroxReaderMode;
        if (state && typeof state.onKeyDown === 'function') {
            document.removeEventListener('keydown', state.onKeyDown, true);
        }
        const host = document.getElementById(HOST_ID) || (state && state.host);
        if (host && host.parentNode) {
            host.parentNode.removeChild(host);
        }
        const prevHtml = state && typeof state.prevHtmlOverflow === 'string' ? state.prevHtmlOverflow : '';
        const prevBody = state && typeof state.prevBodyOverflow === 'string' ? state.prevBodyOverflow : '';
        document.documentElement.style.overflow = prevHtml;
        if (document.body) {
            document.body.style.overflow = prevBody;
        }
        window.__feroxReaderMode = { active: false };
        return 'exited';
    }

    if (window.__feroxReaderMode && window.__feroxReaderMode.active) {
        return exitReaderMode();
    }

    function loadPrefs() {
        const defaults = { theme: 'light', fontSize: 18, width: 'medium' };
        try {
            const raw = window.localStorage.getItem(PREFS_KEY);
            if (!raw) return defaults;
            const parsed = JSON.parse(raw);
            if (!parsed || typeof parsed !== 'object') return defaults;
            const theme = parsed.theme === 'sepia' || parsed.theme === 'dark' ? parsed.theme : 'light';
            const sizeNum = Number(parsed.fontSize);
            const fontSize = Number.isFinite(sizeNum) ? Math.min(24, Math.max(16, Math.round(sizeNum))) : 18;
            const width = parsed.width === 'narrow' || parsed.width === 'wide' ? parsed.width : 'medium';
            return { theme, fontSize, width };
        } catch (_) {
            return defaults;
        }
    }

    function savePrefs(prefs) {
        try {
            window.localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
        } catch (_) {
        }
    }

    function isIgnoredElement(el) {
        if (!el || el.nodeType !== 1) return false;
        try {
            return el.matches(IGNORE_SELECTOR) || Boolean(el.closest(IGNORE_SELECTOR));
        } catch (_) {
            return false;
        }
    }

    function getCleanTextLength(el) {
        if (!el) return 0;
        const text = (el.textContent || '').replace(/\s+/g, ' ').trim();
        return text.length;
    }

    function findMainContentElement() {
        let bestPreferred = null;
        let bestPreferredLen = 0;

        for (const selector of PREFERRED_SELECTORS) {
            let matches = [];
            try {
                matches = Array.from(document.querySelectorAll(selector));
            } catch (_) {
                matches = [];
            }
            for (const el of matches) {
                if (!el || el.id === HOST_ID || isIgnoredElement(el)) continue;
                const pCount = el.querySelectorAll('p').length;
                const textLen = getCleanTextLength(el);
                const score = textLen + pCount * 40;
                if (textLen >= 120 && score > bestPreferredLen) {
                    bestPreferred = el;
                    bestPreferredLen = score;
                }
            }
            if (bestPreferred) {
                return bestPreferred;
            }
        }

        const root = document.body || document.documentElement;
        if (!root) return null;

        const candidates = Array.from(root.querySelectorAll('article, main, section, div'));
        let bestNode = root;
        let bestScore = -1;

        for (const el of candidates) {
            if (!el || el.id === HOST_ID || isIgnoredElement(el)) continue;
            const paragraphs = Array.from(el.querySelectorAll('p')).filter((p) => !isIgnoredElement(p));
            if (paragraphs.length === 0) continue;

            let pTextLen = 0;
            for (const p of paragraphs) {
                pTextLen += getCleanTextLength(p);
            }
            if (pTextLen < 80) continue;

            const totalLen = Math.max(1, getCleanTextLength(el));
            const linkLen = Array.from(el.querySelectorAll('a'))
                .filter((a) => !isIgnoredElement(a))
                .reduce((acc, a) => acc + getCleanTextLength(a), 0);

            const density = pTextLen / totalLen;
            const linkRatio = linkLen / totalLen;
            const score = pTextLen * (0.4 + density) * (1 - Math.min(0.7, linkRatio));

            if (score > bestScore) {
                bestScore = score;
                bestNode = el;
            }
        }

        return bestNode;
    }

    function sanitizeHref(raw) {
        if (typeof raw !== 'string') return null;
        const trimmed = raw.trim();
        if (!trimmed) return null;
        const normalized = trimmed.replace(/[\u0000-\u0020]+/g, '').toLowerCase();
        if (
            normalized.startsWith('javascript:') ||
            normalized.startsWith('data:text/html') ||
            normalized.startsWith('vbscript:')
        ) {
            return null;
        }
        try {
            const resolved = new URL(trimmed, window.location.href);
            const proto = resolved.protocol.toLowerCase();
            if (proto === 'javascript:' || proto === 'vbscript:') return null;
            if (proto === 'data:' && normalized.startsWith('data:text/html')) return null;
            return resolved.href;
        } catch (_) {
            return null;
        }
    }

    function sanitizeImgSrc(raw) {
        if (typeof raw !== 'string') return null;
        const trimmed = raw.trim();
        if (!trimmed) return null;
        const normalized = trimmed.replace(/[\u0000-\u0020]+/g, '').toLowerCase();
        if (
            normalized.startsWith('javascript:') ||
            normalized.startsWith('data:text/html') ||
            normalized.startsWith('vbscript:')
        ) {
            return null;
        }
        if (normalized.startsWith('data:image/')) {
            return trimmed;
        }
        try {
            const resolved = new URL(trimmed, window.location.href);
            if (resolved.protocol === 'http:' || resolved.protocol === 'https:') {
                return resolved.href;
            }
            return null;
        } catch (_) {
            return null;
        }
    }

    function stripDangerousAttributes(el) {
        const attrs = Array.from(el.attributes || []);
        for (const attr of attrs) {
            const name = attr.name.toLowerCase();
            if (name.startsWith('on')) {
                el.removeAttribute(attr.name);
            }
        }
    }

    function sanitizeNode(node, doc) {
        if (!node) return null;
        if (node.nodeType === 3) {
            return doc.createTextNode(node.nodeValue || '');
        }
        if (node.nodeType !== 1) {
            return null;
        }

        const tag = node.tagName.toUpperCase();
        if (STRIP_TAGS.has(tag)) {
            return null;
        }
        try {
            if (node.matches('[role="navigation"], [role="banner"], [aria-hidden="true"]')) {
                return null;
            }
        } catch (_) {
        }

        let targetTag = tag;
        if (tag === 'B') targetTag = 'STRONG';
        else if (tag === 'I') targetTag = 'EM';

        if (!KEEP_TAGS.has(targetTag)) {
            const frag = doc.createDocumentFragment();
            for (const child of Array.from(node.childNodes)) {
                const cleanChild = sanitizeNode(child, doc);
                if (cleanChild) frag.appendChild(cleanChild);
            }
            return frag;
        }

        const cleanEl = doc.createElement(targetTag.toLowerCase());
        stripDangerousAttributes(node);

        if (targetTag === 'A') {
            const safeHref = sanitizeHref(node.getAttribute('href'));
            if (safeHref) {
                cleanEl.setAttribute('href', safeHref);
                cleanEl.setAttribute('target', '_blank');
                cleanEl.setAttribute('rel', 'noopener noreferrer');
            }
            const title = node.getAttribute('title');
            if (title) cleanEl.setAttribute('title', title);
        } else if (targetTag === 'IMG') {
            const rawSrc = node.getAttribute('src') || node.getAttribute('data-src');
            const safeSrc = sanitizeImgSrc(rawSrc);
            if (!safeSrc) return null;
            cleanEl.setAttribute('src', safeSrc);
            cleanEl.setAttribute('loading', 'lazy');
            const alt = node.getAttribute('alt');
            if (alt) cleanEl.setAttribute('alt', alt);
            const title = node.getAttribute('title');
            if (title) cleanEl.setAttribute('title', title);
        } else if (targetTag === 'TD' || targetTag === 'TH') {
            const colspan = node.getAttribute('colspan');
            const rowspan = node.getAttribute('rowspan');
            if (colspan && /^\d+$/.test(colspan)) cleanEl.setAttribute('colspan', colspan);
            if (rowspan && /^\d+$/.test(rowspan)) cleanEl.setAttribute('rowspan', rowspan);
        }

        if (targetTag !== 'IMG' && targetTag !== 'HR' && targetTag !== 'BR') {
            for (const child of Array.from(node.childNodes)) {
                const cleanChild = sanitizeNode(child, doc);
                if (cleanChild) cleanEl.appendChild(cleanChild);
            }
        }

        return cleanEl;
    }

    function extractTitle(sourceEl) {
        const ogTitle = document.querySelector('meta[property="og:title"]');
        const h1 = sourceEl ? sourceEl.querySelector('h1') : document.querySelector('h1');
        const h1Text = h1 ? (h1.textContent || '').replace(/\s+/g, ' ').trim() : '';
        if (h1Text && h1Text.length >= 4 && h1Text.length <= 220) {
            return h1Text;
        }
        const docTitle = (document.title || '').replace(/\s+/g, ' ').trim();
        if (docTitle) return docTitle;
        if (ogTitle && ogTitle.content) return ogTitle.content.trim();
        return window.location.hostname || 'Reader Mode';
    }

    const sourceEl = findMainContentElement();
    const cloned = sourceEl ? sourceEl.cloneNode(true) : document.createElement('div');
    const titleText = extractTitle(sourceEl);

    const sanitizedRoot = document.createElement('div');
    for (const child of Array.from(cloned.childNodes)) {
        const clean = sanitizeNode(child, document);
        if (clean) sanitizedRoot.appendChild(clean);
    }

    // Avoid duplicating the page title if the first heading matches the extracted title
    const firstEl = sanitizedRoot.firstElementChild;
    if (
        firstEl &&
        firstEl.tagName === 'H1' &&
        (firstEl.textContent || '').replace(/\s+/g, ' ').trim().toLowerCase() === titleText.toLowerCase()
    ) {
        firstEl.remove();
    }

    const bodyText = (sanitizedRoot.textContent || '').replace(/\s+/g, ' ').trim();
    const words = bodyText ? bodyText.split(/\s+/).length : 0;
    const readMinutes = Math.max(1, Math.round(words / 220));
    const readingTimeLabel = `${readMinutes} min read`;

    const stale = document.getElementById(HOST_ID);
    if (stale && stale.parentNode) {
        stale.parentNode.removeChild(stale);
    }

    const prevHtmlOverflow = document.documentElement.style.overflow || '';
    const prevBodyOverflow = document.body ? (document.body.style.overflow || '') : '';
    document.documentElement.style.overflow = 'hidden';
    if (document.body) {
        document.body.style.overflow = 'hidden';
    }

    const prefs = loadPrefs();
    const host = document.createElement('div');
    host.id = HOST_ID;
    host.style.cssText = 'position: fixed; inset: 0; z-index: 2147483647; overflow-y: auto; margin: 0; padding: 0; border: 0; display: block;';

    const shadow = host.attachShadow({ mode: 'open' });

    const style = document.createElement('style');
    style.textContent = `
        :host {
            all: initial;
        }
        * {
            box-sizing: border-box;
        }
        .reader-shell {
            --bg: #ffffff;
            --surface: #f4f4f6;
            --border: #e2e2e8;
            --text: #1c1d22;
            --muted: #646773;
            --accent: #2563eb;
            --code-bg: #f1f3f5;
            --quote-border: #3b82f6;
            --reader-font-size: ${prefs.fontSize}px;
            --reader-max-width: ${WIDTH_MAP[prefs.width]}px;
            min-height: 100vh;
            width: 100%;
            background: var(--bg);
            color: var(--text);
            font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
            transition: background-color 160ms ease, color 160ms ease;
        }
        .reader-shell[data-theme="sepia"] {
            --bg: #f5eedc;
            --surface: #ece2c9;
            --border: #d9ccb0;
            --text: #3b2f20;
            --muted: #76654e;
            --accent: #9a5b13;
            --code-bg: #eadfc5;
            --quote-border: #b47427;
        }
        .reader-shell[data-theme="dark"] {
            --bg: #14161a;
            --surface: #1d2026;
            --border: #2c313b;
            --text: #e5e7eb;
            --muted: #9ca3af;
            --accent: #60a5fa;
            --code-bg: #1f242d;
            --quote-border: #60a5fa;
        }
        .reader-toolbar {
            position: sticky;
            top: 0;
            z-index: 10;
            display: flex;
            flex-wrap: wrap;
            align-items: center;
            justify-content: space-between;
            gap: 10px;
            padding: 10px 20px;
            background: var(--surface);
            border-bottom: 1px solid var(--border);
            backdrop-filter: blur(8px);
        }
        .toolbar-group {
            display: flex;
            align-items: center;
            gap: 6px;
        }
        .reading-time {
            display: inline-flex;
            align-items: center;
            gap: 6px;
            font-size: 13px;
            font-weight: 500;
            color: var(--muted);
            padding: 4px 8px;
        }
        .divider {
            width: 1px;
            height: 20px;
            background: var(--border);
            margin: 0 4px;
        }
        .ctrl-btn {
            appearance: none;
            display: inline-flex;
            align-items: center;
            justify-content: center;
            gap: 5px;
            height: 30px;
            padding: 0 10px;
            border-radius: 6px;
            border: 1px solid var(--border);
            background: var(--bg);
            color: var(--text);
            font-size: 12px;
            font-weight: 500;
            cursor: pointer;
            transition: border-color 120ms ease, background-color 120ms ease;
        }
        .ctrl-btn:hover {
            border-color: var(--accent);
        }
        .ctrl-btn[aria-pressed="true"] {
            border-color: var(--accent);
            color: var(--accent);
            font-weight: 600;
        }
        .ctrl-btn:focus-visible {
            outline: 2px solid var(--accent);
            outline-offset: 2px;
        }
        .font-readout {
            min-width: 38px;
            text-align: center;
            font-size: 12px;
            color: var(--muted);
            font-variant-numeric: tabular-nums;
        }
        .reader-main {
            max-width: var(--reader-max-width);
            margin: 0 auto;
            padding: 40px 24px 80px;
            transition: max-width 160ms ease;
        }
        .reader-source {
            font-size: 13px;
            color: var(--muted);
            margin-bottom: 10px;
        }
        .reader-title {
            font-family: Georgia, Cambria, "Times New Roman", Times, serif;
            font-size: calc(var(--reader-font-size) * 1.75);
            line-height: 1.25;
            font-weight: 700;
            margin: 0 0 12px;
            color: var(--text);
        }
        .reader-meta {
            font-size: 13px;
            color: var(--muted);
            padding-bottom: 22px;
            margin-bottom: 28px;
            border-bottom: 1px solid var(--border);
        }
        .reader-content {
            font-family: Georgia, Cambria, "Times New Roman", Times, serif;
            font-size: var(--reader-font-size);
            line-height: 1.72;
            color: var(--text);
            overflow-wrap: break-word;
        }
        .reader-content h1, .reader-content h2, .reader-content h3,
        .reader-content h4, .reader-content h5, .reader-content h6 {
            font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
            line-height: 1.32;
            margin: 1.5em 0 0.6em;
            color: var(--text);
        }
        .reader-content h2 { font-size: 1.4em; }
        .reader-content h3 { font-size: 1.2em; }
        .reader-content p {
            margin: 0 0 1.15em;
        }
        .reader-content ul, .reader-content ol {
            margin: 0 0 1.2em;
            padding-left: 1.5em;
        }
        .reader-content li {
            margin-bottom: 0.45em;
        }
        .reader-content a {
            color: var(--accent);
            text-decoration: underline;
            text-underline-offset: 2px;
        }
        .reader-content blockquote {
            margin: 1.3em 0;
            padding: 0.4em 0 0.4em 1.1em;
            border-left: 3px solid var(--quote-border);
            color: var(--muted);
            font-style: italic;
        }
        .reader-content pre {
            background: var(--code-bg);
            padding: 14px 16px;
            border-radius: 8px;
            overflow-x: auto;
            font-size: 0.85em;
            line-height: 1.5;
            margin: 1.3em 0;
        }
        .reader-content code {
            font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
            background: var(--code-bg);
            padding: 0.12em 0.35em;
            border-radius: 4px;
            font-size: 0.88em;
        }
        .reader-content pre code {
            background: transparent;
            padding: 0;
        }
        .reader-content img {
            max-width: 100%;
            height: auto;
            border-radius: 6px;
            display: block;
            margin: 1.4em auto;
        }
        .reader-content figure {
            margin: 1.5em 0;
        }
        .reader-content figcaption {
            font-size: 0.82em;
            color: var(--muted);
            text-align: center;
            margin-top: 8px;
        }
        .reader-content table {
            width: 100%;
            border-collapse: collapse;
            margin: 1.4em 0;
            font-size: 0.9em;
        }
        .reader-content th, .reader-content td {
            border: 1px solid var(--border);
            padding: 8px 10px;
            text-align: left;
        }
        .reader-content th {
            background: var(--surface);
            font-weight: 600;
        }
        .reader-content hr {
            border: 0;
            border-top: 1px solid var(--border);
            margin: 2em 0;
        }
    `;

    function makeSvg(paths) {
        const svgNS = 'http://www.w3.org/2000/svg';
        const svg = document.createElementNS(svgNS, 'svg');
        svg.setAttribute('width', '14');
        svg.setAttribute('height', '14');
        svg.setAttribute('viewBox', '0 0 24 24');
        svg.setAttribute('fill', 'none');
        svg.setAttribute('stroke', 'currentColor');
        svg.setAttribute('stroke-width', '2');
        svg.setAttribute('stroke-linecap', 'round');
        svg.setAttribute('stroke-linejoin', 'round');
        svg.setAttribute('aria-hidden', 'true');
        for (const d of paths) {
            const path = document.createElementNS(svgNS, 'path');
            path.setAttribute('d', d);
            svg.appendChild(path);
        }
        return svg;
    }

    const ICONS = {
        clock: ['M12 6v6l4 2', 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20z'],
        sun: ['M12 12m-4 0a4 4 0 1 0 8 0a4 4 0 1 0 -8 0', 'M12 2v2', 'M12 20v2', 'M4.93 4.93l1.41 1.41', 'M17.66 17.66l1.41 1.41', 'M2 12h2', 'M20 12h2', 'M6.34 17.66l-1.41 1.41', 'M19.07 4.93l-1.41 1.41'],
        sepia: ['M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20'],
        moon: ['M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z'],
        close: ['M18 6L6 18', 'M6 6l12 12']
    };

    const shell = document.createElement('div');
    shell.className = 'reader-shell';
    shell.setAttribute('data-theme', prefs.theme);

    const toolbar = document.createElement('div');
    toolbar.className = 'reader-toolbar';
    toolbar.setAttribute('role', 'toolbar');
    toolbar.setAttribute('aria-label', 'Reader Mode Controls');

    const leftGroup = document.createElement('div');
    leftGroup.className = 'toolbar-group';
    const timeEl = document.createElement('span');
    timeEl.className = 'reading-time';
    timeEl.appendChild(makeSvg(ICONS.clock));
    const timeTextNode = document.createElement('span');
    timeTextNode.textContent = readingTimeLabel;
    timeEl.appendChild(timeTextNode);
    leftGroup.appendChild(timeEl);

    const rightGroup = document.createElement('div');
    rightGroup.className = 'toolbar-group';

    const themeButtons = {};
    const themeDefs = [
        { id: 'light', label: 'Light', icon: ICONS.sun },
        { id: 'sepia', label: 'Sepia', icon: ICONS.sepia },
        { id: 'dark', label: 'Dark', icon: ICONS.moon }
    ];
    for (const def of themeDefs) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'ctrl-btn';
        btn.appendChild(makeSvg(def.icon));
        const span = document.createElement('span');
        span.textContent = def.label;
        btn.appendChild(span);
        btn.setAttribute('aria-pressed', String(prefs.theme === def.id));
        btn.addEventListener('click', () => {
            prefs.theme = def.id;
            shell.setAttribute('data-theme', prefs.theme);
            for (const key of Object.keys(themeButtons)) {
                themeButtons[key].setAttribute('aria-pressed', String(key === prefs.theme));
            }
            savePrefs(prefs);
        });
        themeButtons[def.id] = btn;
        rightGroup.appendChild(btn);
    }

    const div1 = document.createElement('span');
    div1.className = 'divider';
    rightGroup.appendChild(div1);

    const fontDownBtn = document.createElement('button');
    fontDownBtn.type = 'button';
    fontDownBtn.className = 'ctrl-btn';
    fontDownBtn.textContent = 'A-';
    fontDownBtn.title = 'Decrease font size';

    const fontReadout = document.createElement('span');
    fontReadout.className = 'font-readout';
    fontReadout.textContent = `${prefs.fontSize}px`;

    const fontUpBtn = document.createElement('button');
    fontUpBtn.type = 'button';
    fontUpBtn.className = 'ctrl-btn';
    fontUpBtn.textContent = 'A+';
    fontUpBtn.title = 'Increase font size';

    function updateFontSize(delta) {
        prefs.fontSize = Math.min(24, Math.max(16, prefs.fontSize + delta));
        shell.style.setProperty('--reader-font-size', `${prefs.fontSize}px`);
        fontReadout.textContent = `${prefs.fontSize}px`;
        savePrefs(prefs);
    }

    fontDownBtn.addEventListener('click', () => updateFontSize(-1));
    fontUpBtn.addEventListener('click', () => updateFontSize(1));
    rightGroup.appendChild(fontDownBtn);
    rightGroup.appendChild(fontReadout);
    rightGroup.appendChild(fontUpBtn);

    const div2 = document.createElement('span');
    div2.className = 'divider';
    rightGroup.appendChild(div2);

    const widthButtons = {};
    const widthDefs = [
        { id: 'narrow', label: 'Narrow' },
        { id: 'medium', label: 'Medium' },
        { id: 'wide', label: 'Wide' }
    ];
    for (const def of widthDefs) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'ctrl-btn';
        btn.textContent = def.label;
        btn.setAttribute('aria-pressed', String(prefs.width === def.id));
        btn.addEventListener('click', () => {
            prefs.width = def.id;
            shell.style.setProperty('--reader-max-width', `${WIDTH_MAP[prefs.width]}px`);
            for (const key of Object.keys(widthButtons)) {
                widthButtons[key].setAttribute('aria-pressed', String(key === prefs.width));
            }
            savePrefs(prefs);
        });
        widthButtons[def.id] = btn;
        rightGroup.appendChild(btn);
    }

    const div3 = document.createElement('span');
    div3.className = 'divider';
    rightGroup.appendChild(div3);

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'ctrl-btn';
    closeBtn.appendChild(makeSvg(ICONS.close));
    const closeText = document.createElement('span');
    closeText.textContent = 'Close (Esc)';
    closeBtn.appendChild(closeText);
    closeBtn.addEventListener('click', () => {
        exitReaderMode();
    });
    rightGroup.appendChild(closeBtn);

    toolbar.appendChild(leftGroup);
    toolbar.appendChild(rightGroup);

    const main = document.createElement('main');
    main.className = 'reader-main';

    const sourceLabel = document.createElement('div');
    sourceLabel.className = 'reader-source';
    sourceLabel.textContent = window.location.hostname || window.location.href;

    const heading = document.createElement('h1');
    heading.className = 'reader-title';
    heading.textContent = titleText;

    const meta = document.createElement('div');
    meta.className = 'reader-meta';
    meta.textContent = `${readingTimeLabel} - ${words} words`;

    const contentContainer = document.createElement('div');
    contentContainer.className = 'reader-content';
    if (sanitizedRoot.childNodes.length === 0) {
        const emptyMsg = document.createElement('p');
        emptyMsg.textContent = 'No readable article content found on this page.';
        contentContainer.appendChild(emptyMsg);
    } else {
        contentContainer.appendChild(sanitizedRoot);
    }

    main.appendChild(sourceLabel);
    main.appendChild(heading);
    main.appendChild(meta);
    main.appendChild(contentContainer);

    shell.appendChild(toolbar);
    shell.appendChild(main);

    shadow.appendChild(style);
    shadow.appendChild(shell);

    const mountTarget = document.documentElement || document.body;
    mountTarget.appendChild(host);

    const onKeyDown = (event) => {
        if (event.key === 'Escape') {
            event.preventDefault();
            event.stopPropagation();
            exitReaderMode();
        }
    };
    document.addEventListener('keydown', onKeyDown, true);

    window.__feroxReaderMode = {
        active: true,
        host,
        prevHtmlOverflow,
        prevBodyOverflow,
        onKeyDown
    };

    return 'entered';
})()"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_mode_script_contains_required_controls_and_sanitization() {
        assert!(!READER_MODE_TOGGLE_SCRIPT.is_empty());
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("__feroxReaderMode"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("ferox-reader-host"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("ferox_reader_prefs"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("attachShadow"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("javascript:"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("data:text/html"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("'entered'"));
        assert!(READER_MODE_TOGGLE_SCRIPT.contains("'exited'"));
    }
}
