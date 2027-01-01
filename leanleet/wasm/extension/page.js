// Adds Lean4 to LeetCode's languages. To LeetCode it is C: the C that leanleet makes of the Lean is put in
// LeetCode's own editor, and an editor for the Lean is laid over that one.

(() => {
  const OPTION = "[data-e2e-locator=lang-option]";
  const SELECTOR = "[data-e2e-locator=lang-selector-button]";
  const SEND = "[data-e2e-locator=console-run-button],[data-e2e-locator=console-submit-button]";
  const GENERATED = "// Generated from Lean 4 by leanleet";

  // Not in contests, whose rules forbid to generate code. Their problems have other addresses.
  const problem = () => location.pathname.match(/^\/problems\/([^/]+)/)?.[1];
  const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
  const key = (what, slug) => `leanleet:${what}:${slug}`;

  async function until(what, ms = 10000) {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) {
      const x = what();
      if (x) return x;
    }
    throw new Error("LeetCode's page is not as leanleet expects it.");
  }

  // --- leanleet ------------------------------------------------------------------------------------

  let lastId = 0;
  const waiting = new Map();
  window.addEventListener("message", ({ source, data }) => {
    if (source !== window || data?.leanleet !== "reply") return;
    waiting.get(data.id)?.(data);
    waiting.delete(data.id);
  });
  function ask(signature, source) {
    return new Promise((done) => {
      const id = ++lastId;
      waiting.set(id, done);
      window.postMessage({ leanleet: "request", id, signature, source }, window.origin);
    });
  }

  // --- Lean in LeetCode's editor -------------------------------------------------------------------

  const SYMBOLS = {
    "->": "→", to: "→", "<-": "←", l: "←", iff: "↔", fun: "fun", lam: "λ", forall: "∀", ex: "∃", and: "∧",
    or: "∨", not: "¬", ne: "≠", le: "≤", ge: "≥", in: "∈", notin: "∉", sub: "⊆", cap: "∩", cup: "∪",
    empty: "∅", times: "×", cdot: "·", ".": "·", "<": "⟨", ">": "⟩", "<>": "⟨⟩", f: "‹", x: "×", t: "▸",
    N: "ℕ", Z: "ℤ", a: "α", b: "β", g: "γ", d: "δ", e: "ε", s: "σ", p: "π", 0: "₀", 1: "₁", 2: "₂",
    "^-1": "⁻¹", "^2": "²", xor: "^^^", land: "&&&", lor: "|||", comp: "∘", top: "⊤", bot: "⊥", "|-": "⊢",
  };

  function registerLean(monaco) {
    if (monaco.languages.getLanguages().some((l) => l.id === "lean4")) return;
    monaco.languages.register({ id: "lean4" });
    monaco.languages.setLanguageConfiguration("lean4", {
      comments: { lineComment: "--", blockComment: ["/-", "-/"] },
      brackets: [["(", ")"], ["[", "]"], ["{", "}"], ["⟨", "⟩"]],
      autoClosingPairs: ["()", "[]", "{}", "⟨⟩", '""'].map(([open, close]) => ({ open, close })),
      onEnterRules: [{ beforeText: /(:=|\bby|\bdo|\bwhere|=>|\bthen|\belse)\s*$/, action: { indentAction: 1 } }],
    });
    monaco.languages.setMonarchTokensProvider("lean4", {
      unicode: true,
      keywords: ("abbrev at axiom by calc catch class continue break decreasing_by def deriving do else end " +
        "example exists extends finally for forall from fun have if import in inductive infix instance let " +
        "local macro match mut mutual namespace notation open opaque partial private protected return " +
        "section set_option show structure suffices syntax termination_by then theorem lemma try universe " +
        "unless unsafe variable where while with").split(" "),
      types: "Type Prop Sort Nat Int Bool Char String Float Array List Option Unit Fin Except".split(" "),
      tokenizer: {
        root: [
          [/--.*$/, "comment"],
          [/\/-/, "comment", "@comment"],
          [/"/, "string", "@string"],
          [/'(\\.|[^\\'])'/, "string"],
          [/\b(sorry|admit)\b/, "invalid"],
          [/#\w+/, "keyword"],
          [/\b\d+(\.\d+)?([eE][-+]?\d+)?\b|\b0[xX][\da-fA-F]+\b/, "number"],
          [/[\p{L}_][\p{L}\p{N}_'!?₀-₉]*/u, { cases: { "@keywords": "keyword", "@types": "type", "@default": "identifier" } }],
        ],
        comment: [[/[^/-]+/, "comment"], [/\/-/, "comment", "@push"], [/-\//, "comment", "@pop"], [/[/-]/, "comment"]],
        string: [[/[^\\"]+/, "string"], [/\\./, "string.escape"], [/"/, "string", "@pop"]],
      },
    });
    // `\to` and the like, as in other editors for Lean.
    monaco.languages.registerCompletionItemProvider("lean4", {
      triggerCharacters: ["\\"],
      provideCompletionItems(model, { lineNumber, column }) {
        const typed = model.getLineContent(lineNumber).slice(0, column - 1).match(/\\[^\s\\]*$/)?.[0];
        if (!typed) return { suggestions: [] };
        const range = new monaco.Range(lineNumber, column - typed.length, lineNumber, column);
        return {
          suggestions: Object.entries(SYMBOLS).map(([name, symbol]) => ({
            label: `\\${name}`, filterText: `\\${name}`, insertText: symbol, detail: symbol, kind: 17, range,
          })),
        };
      },
    });
  }

  // --- The editor over LeetCode's ------------------------------------------------------------------

  // What there is while the language is Lean4.
  let on = null;

  const leetcodeEditor = () =>
    window.monaco?.editor.getEditors().find((e) => e.getContainerDomNode().closest("[data-track-load=code_editor]"));

  function fromComment(text) {
    const c = text.match(/^\/\/ For: (.*)$/m)?.[1];
    return c?.startsWith('"') ? JSON.parse(c) : c;
  }

  /// LeetCode's own C, even if its editor has something else by now.
  function signatureOf(slug, text) {
    const known = localStorage.getItem(key("signature", slug));
    if (known) return known;
    let found = null;
    (function look(x, depth) {
      if (found || !x || typeof x !== "object" || depth > 12) return;
      if (x.titleSlug === slug && Array.isArray(x.codeSnippets))
        found = x.codeSnippets.find((s) => s.langSlug === "c")?.code ?? null;
      for (const y of Object.values(x)) look(y, depth + 1);
    })(window.__NEXT_DATA__ ?? null, 0);
    found ??= text.startsWith(GENERATED) ? fromComment(text) : text;
    localStorage.setItem(key("signature", slug), found);
    return found;
  }

  function say(text, color = "") {
    on.status.textContent = text;
    on.status.style.color = color;
  }

  // Spaces that come along when text is copied, and that Lean does not take. One for one, so that the
  // places of errors stay right.
  const plain = (text) => text.replace(/[\u00a0\u2000-\u200b\u202f\u205f\u2060\u3000\ufeff]/g, " ");

  function whyNot({ line, column, text }, source) {
    const char = [...(source.split(/\r?\n/)[line - 1] ?? "")].slice(column).find((c) => c !== " ");
    const hint = text === "expected token" && char
      ? `Lean does not know “${char}” (U+${char.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")}) here.`
      : text.startsWith("invalid 'import'") ? "imports go first. Is the stub still above it?"
      : /^Unknown identifier `Std\./.test(text) ? `${text.split("\n")[0]}. Is its import missing?`
      : text.split("\n")[0];
    return `Line ${line}: ${hint}`;
  }

  async function compile() {
    const me = on;
    const source = me.editor.getValue();
    me.ready = false;
    me.compiling = true;
    say("Compiling…");
    const start = performance.now();
    const r = await ask(me.signature, plain(source));
    const seconds = ((performance.now() - start) / 1000).toFixed(1);
    if (on !== me || source !== me.editor.getValue()) return;
    me.compiling = false;
    const severity = { error: 8, warning: 4, information: 2 };
    const messages = r.messages ?? [];
    window.monaco.editor.setModelMarkers(me.editor.getModel(), "leanleet", messages.map((m) => ({
      severity: severity[m.severity] ?? 2, message: m.text,
      startLineNumber: m.line, startColumn: m.column + 1, endLineNumber: m.endLine, endColumn: m.endColumn + 1,
    })));
    const errors = messages.filter((m) => m.severity === "error");
    if (r.c) me.below.getModel().setValue(r.c);
    if (r.c && me.below.getModel().getValue() !== r.c) {
      me.why = "LeetCode's editor did not take all of the C.";
      say(me.why, "#ef4743");
    } else if (r.c) {
      me.ready = true;
      // That does not change the C, but nothing is proved.
      const unproved = messages.find((m) => /uses .?sorry/.test(m.text));
      say(`Ready: ${Math.ceil(r.c.length / 1024)} KB of C in ${seconds} s` +
        (unproved ? `, but line ${unproved.line} is not proved, as it has a \`sorry\`` : ""), unproved ? "#ffa116" : "#2cbb5d");
    } else {
      me.why = r.error ?? (errors[0] ? whyNot(errors[0], plain(source)) : "There is no C.");
      say(me.why, "#ef4743");
    }
    // Run or Submit was pressed while this was not ready yet.
    const button = me.pressed;
    me.pressed = null;
    if (me.ready && button?.isConnected) button.click();
  }

  function mount() {
    const { below, slug } = on;
    const place = below.getContainerDomNode().parentElement;
    const box = document.createElement("div");
    box.id = "leanleet";
    box.style.cssText = "position:absolute;inset:0;z-index:5;display:flex;flex-direction:column;" +
      "background:var(--vscode-editor-background,#fff)";
    const area = document.createElement("div");
    area.style.cssText = "flex:1;min-height:0";
    const bar = document.createElement("div");
    bar.style.cssText = "display:flex;gap:12px;justify-content:space-between;padding:2px 12px;font-size:12px";
    const status = document.createElement("span");
    status.style.cssText = "overflow:hidden;text-overflow:ellipsis;white-space:nowrap";
    const again = document.createElement("button");
    again.textContent = "Start over";
    again.style.cssText = "flex:none;opacity:.7";
    bar.append(status, again);
    box.append(area, bar);
    place.append(box);

    const monaco = window.monaco;
    registerLean(monaco);
    const editor = monaco.editor.create(area, {
      value: on.source, language: "lean4", automaticLayout: true, minimap: { enabled: false }, tabSize: 2,
      insertSpaces: true, fontSize: below.getRawOptions().fontSize, scrollBeyondLastLine: false,
      unicodeHighlight: { ambiguousCharacters: false }, fixedOverflowWidgets: true,
      quickSuggestions: false, wordBasedSuggestions: "currentDocument",
    });
    again.onclick = () => {
      if (confirm("Put back what the Lean started as?")) editor.setValue(on.stub);
    };
    let timer = 0;
    editor.onDidChangeModelContent(() => {
      on.source = editor.getValue();
      on.ready = false;
      on.compiling = true;
      on.pressed = null;
      say("Compiling…");
      localStorage.setItem(key("source", slug), on.source);
      clearTimeout(timer);
      timer = setTimeout(compile, 600);
    });
    Object.assign(on, { box, editor, status });
    editor.focus();
    compile();
  }

  function unmount() {
    if (!on) return;
    on.editor?.getModel()?.dispose();
    on.editor?.dispose();
    on.box?.remove();
    on = null;
    label();
  }

  /// The button says what the language is, and is LeetCode's otherwise.
  function label() {
    const text = [...(document.querySelector(SELECTOR)?.childNodes ?? [])].find((n) => n.nodeType === 3);
    if (!text) return;
    if (on && text.nodeValue === "C") text.nodeValue = "Lean4";
    if (!on && text.nodeValue === "Lean4") text.nodeValue = "C";
  }

  let choosing = false;
  async function choose() {
    if (on || choosing) return;
    choosing = true;
    try {
      const slug = problem();
      const below = await until(leetcodeEditor);
      if (below.getModel().getLanguageId() !== "c") {
        const option = () => document.querySelector(`${OPTION}[data-e2e-lang=c]`);
        if (!option()) document.querySelector(SELECTOR).click();
        (await until(option)).click();
        await until(() => below.getModel()?.getLanguageId() === "c");
        await sleep(200); // The text comes after the language.
      } else if (document.querySelector(OPTION)) {
        document.querySelector(SELECTOR).click(); // Closes the menu.
      }
      const text = below.getModel().getValue();
      const signature = signatureOf(slug, text);
      const { stub, error } = await ask(signature);
      if (error) {
        localStorage.removeItem(key("signature", slug));
        throw new Error(error);
      }
      if (problem() !== slug) return;
      const before = text.startsWith(GENERATED) ? text.match(/\n\/\*\n([^]*?)\n\*\/\n/)?.[1] : null;
      const source = localStorage.getItem(key("source", slug)) ?? before ?? stub;
      on = { slug, below, signature, stub, source, ready: false, pressed: null };
      localStorage.setItem("leanleet:on", "1");
      mount();
      label();
    } catch (e) {
      localStorage.removeItem("leanleet:on");
      alert(`Lean4: ${e.message}`);
    } finally {
      choosing = false;
    }
  }

  // --- LeetCode's menu and buttons -----------------------------------------------------------------

  function addOption() {
    const c = document.querySelector(`${OPTION}[data-e2e-lang=c]`);
    if (!c || !problem() || document.querySelector(`${OPTION}[data-e2e-lang=lean4]`)) return;
    const lean = c.cloneNode(true);
    lean.dataset.e2eLang = "lean4";
    const text = [...lean.querySelectorAll("div")].find((d) => d.textContent === "C" && !d.children.length);
    if (text) text.textContent = "Lean4";
    lean.querySelectorAll("svg")[1]?.remove();
    const mark = (option, yes) => option.querySelector("svg")?.classList.toggle("invisible", !yes);
    mark(lean, !!on);
    if (on) mark(c, false);
    lean.addEventListener("click", choose);
    c.parentElement.parentElement.lastElementChild.append(lean);
  }

  document.addEventListener("click", (event) => {
    if (!on || !(event.target instanceof Element)) return;
    const option = event.target.closest(OPTION);
    if (option && option.dataset.e2eLang !== "lean4") {
      localStorage.removeItem("leanleet:on");
      unmount();
      return;
    }
    const button = event.target.closest(SEND);
    if (!button || on.ready) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (on.compiling) on.pressed = button;
    say(on.compiling ? "Compiling first…" : `Not sent. ${on.why}`, "#ffa116");
  }, true);

  // LeetCode's keys for Run and Submit would send what its editor has from before.
  document.addEventListener("keydown", (event) => {
    if (!on || on.ready || !(event.ctrlKey || event.metaKey) || !["Enter", "'"].includes(event.key)) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    say(on.compiling ? "Not sent: still compiling." : `Not sent. ${on.why}`, "#ffa116");
  }, true);

  // The page changes without being loaded again.
  setInterval(() => {
    addOption();
    if (on && on.slug !== problem()) unmount();
    else if (on && !on.box.isConnected) {
      const below = leetcodeEditor();
      if (below) {
        on.editor.dispose();
        on.below = below;
        mount();
      }
    }
    if (on) label();
    if (!on && !choosing && problem() && localStorage.getItem("leanleet:on") && leetcodeEditor()) choose();
  }, 150);
})();
