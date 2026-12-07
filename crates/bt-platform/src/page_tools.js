(function (requestText) {
  "use strict";
  var request = JSON.parse(requestText);
  var limits = request.limits;
  var INTERACTIVE = [
    "a[href]", "button", "input", "select", "textarea", "summary",
    "[role=button]", "[role=link]", "[role=checkbox]", "[role=radio]", "[role=tab]",
    "[role=menuitem]", "[role=option]", "[role=switch]", "[role=textbox]", "[role=combobox]",
    "[role=searchbox]", "[role=slider]", "[contenteditable='']", "[contenteditable=true]"
  ].join(",");
  var LANDMARKS = {
    main: 1, navigation: 1, banner: 1, contentinfo: 1, complementary: 1, form: 1, search: 1,
    region: 1, dialog: 1, list: 1, table: 1
  };
  var IMPLICIT = {
    A: "link", BUTTON: "button", SELECT: "combobox", TEXTAREA: "textbox", SUMMARY: "button",
    NAV: "navigation", MAIN: "main", HEADER: "banner", FOOTER: "contentinfo",
    ASIDE: "complementary", FORM: "form", UL: "list", OL: "list", LI: "listitem",
    TABLE: "table", IMG: "img", DIALOG: "dialog", H1: "heading", H2: "heading", H3: "heading",
    H4: "heading", H5: "heading", H6: "heading"
  };
  var INPUT_ROLES = {
    checkbox: "checkbox", radio: "radio", button: "button", submit: "button", reset: "button",
    image: "button", range: "slider", search: "searchbox", hidden: "none"
  };
  // How many reads and how many proposals' elements this world keeps for its document.
  var READS_KEPT = 4;
  var PINS_KEPT = 32;

  // **What this world keeps for this document**: the elements each read named, as the nodes
  // themselves, and each proposal's element. Kept on this world's own global, which the page's
  // scripts do not share and which a new document — a reload of the same address included — does
  // not inherit: an act whose read or proposal is not here is one on another document.
  var STORE = "__folioPageTools";
  var store = globalThis[STORE];
  if (!store || store.document !== document) {
    store = { document: document, reads: {}, readOrder: [], pins: {}, pinOrder: [] };
    Object.defineProperty(globalThis, STORE, { value: store, configurable: true, writable: true });
  }

  // **Every cut is said**: anything this answer leaves out or shortens sets `cut`.
  var cut = false;

  // **The one way a string is cut** (title, labels, values, lines, text, the address): at most
  // `units` UTF-16 units, never ending inside a surrogate pair — a lone high surrogate is no
  // Unicode scalar, and the host's JSON reader refuses the whole answer for one.
  function cutAt(text, units) {
    if (text.length <= units) { return text; }
    var end = Math.max(0, units);
    var last = text.charCodeAt(end - 1);
    if (end > 0 && last >= 0xd800 && last <= 0xdbff) { end -= 1; }
    return text.slice(0, end);
  }

  function collapsed(text) {
    return String(text === null || text === undefined ? "" : text).replace(/\s+/g, " ").trim();
  }

  // **A label, clipped as it is made**: only a bounded prefix of the source is collapsed — four
  // times the bound and a little, since collapsing only shortens — and every cut is said.
  function clip(text, bound) {
    var source = String(text === null || text === undefined ? "" : text);
    var room = bound * 4 + 64;
    var longer = source.length > room;
    var said = collapsed(longer ? cutAt(source, room) : source);
    if (said.length > bound || longer) {
      cut = true;
      return cutAt(said, bound);
    }
    return said;
  }

  // **The nodes one name may visit**, every node counted (elements included), so a name is the same
  // whenever it is computed — at the read, in the outline and at the act — and never unbounded.
  var NAME_NODES = 2048;
  var nameNodes = 0;

  // **An element's text, read only as far as a name needs**: its nodes in order, every node the
  // walk crosses (a comment's, a processing instruction's included: the mask shows all, so none
  // is crossed uncharged) charged to the name's own budget, the text under its character budget,
  // every cut at a scalar boundary and said.
  var SHOW_ALL = 0xFFFFFFFF;
  function textWithin(element, bound) {
    var owner = element.ownerDocument;
    var walker = owner.createTreeWalker(element, SHOW_ALL, null);
    var parts = [];
    var length = 0;
    var room = bound * 4 + 64;
    for (var node = walker.nextNode(); node; node = walker.nextNode()) {
      nameNodes += 1;
      if (nameNodes > NAME_NODES) { cut = true; break; }
      if (node.nodeType !== 3) { continue; }
      var piece = node.nodeValue;
      if (piece.length > room - length) {
        parts.push(cutAt(piece, room - length));
        cut = true;
        break;
      }
      parts.push(piece);
      length += piece.length;
    }
    return parts.join("");
  }

  // **The answer's size, budgeted as it is collected**: every value is charged its UTF-8 length as
  // JSON before it is added, and what does not fit is left out and said cut — so an answer never
  // passes the host's ceiling, however much the page holds.
  var budget = limits.bytes;
  function utf8Length(text) {
    var bytes = 0;
    for (var at = 0; at < text.length; at += 1) {
      var unit = text.charCodeAt(at);
      if (unit < 0x80) {
        bytes += 1;
      } else if (unit < 0x800) {
        bytes += 2;
      } else if (unit >= 0xd800 && unit <= 0xdbff && at + 1 < text.length
          && text.charCodeAt(at + 1) >= 0xdc00 && text.charCodeAt(at + 1) <= 0xdfff) {
        bytes += 4;
        at += 1;
      } else {
        bytes += 3;
      }
    }
    return bytes;
  }
  function spend(value) {
    var size = utf8Length(JSON.stringify(value)) + 1;
    if (size > budget) {
      cut = true;
      return false;
    }
    budget -= size;
    return true;
  }

  function mint() {
    var bytes = new Uint8Array(16);
    crypto.getRandomValues(bytes);
    var token = "";
    for (var at = 0; at < bytes.length; at += 1) {
      token += (bytes[at] + 256).toString(16).slice(1);
    }
    return token;
  }

  function roleOf(element) {
    var explicit = element.getAttribute("role");
    if (explicit) {
      return clip(explicit.split(/\s+/)[0], limits.label);
    }
    if (element.tagName === "INPUT") {
      return INPUT_ROLES[(element.getAttribute("type") || "text").toLowerCase()] || "textbox";
    }
    if (element.tagName === "SELECT" && element.multiple) {
      return "listbox";
    }
    if (element.isContentEditable && element.getAttribute("contenteditable") !== null) {
      return "textbox";
    }
    return IMPLICIT[element.tagName] || "generic";
  }

  function textOfIds(element, ids) {
    var owner = element.ownerDocument;
    if (ids.length > limits.label * 4) { cut = true; }
    var named = cutAt(ids, limits.label * 4).split(/\s+/);
    if (named.length > 16) { cut = true; }
    return named.slice(0, 16).map(function (id) {
      var named = owner.getElementById(id);
      return named ? textWithin(named, limits.label) : "";
    }).join(" ");
  }

  // **An element's labels, found within a bound** (Codex's sixth review): not the browser's live
  // `labels`, whose length alone can walk the whole document for a control with none. A labelable
  // control's label is the one around it (when that label names no other control) and, when it
  // has an id, those whose `for` names it — at most sixteen, more said cut.
  var LABELABLE = { BUTTON: true, INPUT: true, METER: true, OUTPUT: true, PROGRESS: true,
    SELECT: true, TEXTAREA: true };
  var LABELS_KEPT = 16;
  function labelsOf(element) {
    if (!LABELABLE[element.tagName]) { return []; }
    if (element.tagName === "INPUT" && own(element, "HTMLInputElement", "type") === "hidden") {
      return [];
    }
    var found = [];
    var around = element.parentElement ? element.parentElement.closest("label") : null;
    var id = element.getAttribute("id");
    if (around && (!around.hasAttribute("for") || around.getAttribute("for") === id)) {
      found.push(around);
    }
    if (id) {
      var escaped = String(id).replace(/["\\]/g, "\\$&");
      var named = element.ownerDocument.querySelectorAll('label[for="' + escaped + '"]');
      for (var at = 0; at < named.length; at += 1) {
        if (named[at] === around) { continue; }
        if (found.length >= LABELS_KEPT) { cut = true; break; }
        found.push(named[at]);
      }
    }
    return found;
  }

  // **The one name of an element in this answer**: computed once, with its own budget, and kept.
  var names = new Map();
  function nameOf(element) {
    var known = names.get(element);
    if (known !== undefined) { return known; }
    nameNodes = 0;
    var name = computeName(element);
    names.set(element, name);
    return name;
  }
  function computeName(element) {
    var labelledby = element.getAttribute("aria-labelledby");
    if (labelledby) {
      var byIds = clip(textOfIds(element, labelledby), limits.label);
      if (byIds) { return byIds; }
    }
    var label = element.getAttribute("aria-label");
    var labelled = label ? clip(label, limits.label) : "";
    if (labelled) { return labelled; }
    // The element's labels, found within a bound and past sixteen said cut.
    var found = labelsOf(element);
    if (found.length) {
      var labels = "";
      for (var each = 0; each < found.length; each += 1) {
        labels += " " + textWithin(found[each], limits.label);
      }
      var byLabels = clip(labels, limits.label);
      if (byLabels) { return byLabels; }
    }
    var alt = element.getAttribute("alt");
    if (alt) { return clip(alt, limits.label); }
    if (element.tagName === "INPUT") {
      var type = (element.getAttribute("type") || "text").toLowerCase();
      if (type === "submit" || type === "button" || type === "reset") {
        return clip(element.value, limits.label);
      }
    } else if (element.tagName !== "SELECT" && element.tagName !== "TEXTAREA"
        && !(element.isContentEditable && element.getAttribute("contenteditable") !== null)) {
      var own = clip(textWithin(element, limits.label), limits.label);
      if (own) { return own; }
    }
    return clip(element.getAttribute("title") || element.getAttribute("placeholder") || "",
      limits.label);
  }

  function valueOf(element) {
    if (element.tagName === "INPUT") {
      var type = (element.getAttribute("type") || "text").toLowerCase();
      if (type === "checkbox" || type === "radio") {
        return element.checked ? "checked" : "unchecked";
      }
      if (type === "password") { return null; }
      return clip(element.value, limits.label);
    }
    if (element.tagName === "TEXTAREA" || element.tagName === "SELECT") {
      return clip(element.value, limits.label);
    }
    return null;
  }

  function shown(element) {
    var box = element.getBoundingClientRect();
    if (box.width === 0 && box.height === 0) { return false; }
    var view = element.ownerDocument.defaultView;
    if (!view) { return false; }
    var style = view.getComputedStyle(element);
    return style.visibility !== "hidden" && style.display !== "none";
  }

  // What an act on an element depends on beyond its look: where a link goes, the form it belongs
  // to and where that form sends, and an input's type.
  function linkOf(element) {
    return typeof element.href === "string" ? element.href
      : (element.getAttribute("href") || null);
  }
  // The getter of `name` on `proto` in `element`'s own realm, called on it — so a form control
  // named `action` or `method` (which shadows the form's own property) changes nothing read here.
  function own(element, proto, name) {
    var realm = element.ownerDocument.defaultView;
    var descriptor = realm && Object.getOwnPropertyDescriptor(realm[proto].prototype, name);
    return descriptor ? descriptor.get.call(element) : undefined;
  }
  // **The form that owns `element`, as the browser says** — a native control's own `form` getter,
  // whose null is no owner, never an ancestor's; an element that is no form control has none.
  var FORM_CONTROLS = { BUTTON: "HTMLButtonElement", INPUT: "HTMLInputElement",
    SELECT: "HTMLSelectElement", TEXTAREA: "HTMLTextAreaElement" };
  function formOf(element) {
    var proto = FORM_CONTROLS[element.tagName];
    return proto ? own(element, proto, "form") || null : null;
  }
  // **Whether Folio's submit may follow an act on `element`**: only a field — an input that is no
  // button of any kind, a text area, a select — and only one a form owns. A submit control is
  // acted on by its own click alone; a button, a reset or anything that is no field is not sent.
  var NOT_FIELDS = { submit: true, image: true, button: true, reset: true };
  function submitsAsField(element) {
    if (element.tagName === "INPUT") {
      if (NOT_FIELDS[own(element, "HTMLInputElement", "type")]) { return false; }
    } else if (element.tagName !== "TEXTAREA" && element.tagName !== "SELECT") {
      return false;
    }
    return formOf(element) !== null;
  }
  // **A form's own four settings, as the browser reads them** — where it sends, how, with which
  // encoding, to which target (the document's `<base target>` when the form names none) — each
  // read through the native getter or method, so a control named `action`, `method`,
  // `hasAttribute` … shadows nothing here. Compared field by field.
  function formSettings(form) {
    if (!form) { return null; }
    var realm = form.ownerDocument.defaultView;
    var hasAttribute = realm.Element.prototype.hasAttribute;
    var target = hasAttribute.call(form, "target") ? own(form, "HTMLFormElement", "target") : null;
    if (target === null) {
      var base = realm.Document.prototype.querySelector.call(form.ownerDocument, "base[target]");
      target = base ? own(base, "HTMLBaseElement", "target") : "";
    }
    return {
      action: String(own(form, "HTMLFormElement", "action")),
      method: String(own(form, "HTMLFormElement", "method")),
      enctype: String(own(form, "HTMLFormElement", "enctype")),
      target: String(target)
    };
  }
  function sameSettings(one, other) {
    if (one === null || other === null) { return one === other; }
    return one.action === other.action && one.method === other.method
      && one.enctype === other.enctype && one.target === other.target;
  }
  function typeOf(element) {
    return element.tagName === "INPUT" || element.tagName === "BUTTON"
      ? String(element.getAttribute("type") || "").toLowerCase() : null;
  }

  // The walk: the top document, the open shadow roots and the same-origin frames, in one order
  // that does not depend on what is shown — so an element keeps its number while a menu opens.
  // The nodes it visits are bounded as they are queued, never after.
  var queued = 0;
  var candidates = [];
  var outline = [];
  var top = { element: null, document: document, href: String(location.href), parent: null, name: "0" };

  function visit(element, frame, depth) {
    var role = roleOf(element);
    var interactive = element.matches(INTERACTIVE) && role !== "none";
    var index = -1;
    if (interactive) {
      candidates.push({ element: element, frame: frame });
      index = candidates.length;
    }
    if (request.mode === "outline") {
      var heading = role === "heading";
      if ((interactive || heading || LANDMARKS[role] || (role === "img" && element.getAttribute("alt")))
          && shown(element)) {
        var line = new Array(depth + 1).join("  ") + role;
        if (heading) { line += " " + (element.getAttribute("aria-level") || element.tagName.slice(1)); }
        var name = nameOf(element);
        if (name) { line += " \"" + name + "\""; }
        if (index > 0) { line += " [e" + index + "]"; }
        if (line.length > limits.line) {
          line = cutAt(line, limits.line);
          cut = true;
        }
        if (outline.length < limits.outline) {
          outline.push(line);
        } else {
          cut = true;
        }
        if (LANDMARKS[role]) { return depth + 1; }
      }
    }
    return depth;
  }

  function enqueue(stack, node, depth, frame) {
    if (queued >= limits.nodes) {
      cut = true;
      return false;
    }
    queued += 1;
    stack.push({ node: node, depth: depth, frame: frame });
    return true;
  }

  var frameOrdinals = [];
  function frameOrdinal(frameElement) {
    var known = frameOrdinals.indexOf(frameElement);
    if (known >= 0) { return known; }
    frameOrdinals.push(frameElement);
    return frameOrdinals.length - 1;
  }

  function walk(root, frame, depth) {
    var stack = [];
    enqueue(stack, root, depth, frame);
    while (stack.length) {
      var at = stack.pop();
      var node = at.node;
      var below = at.depth;
      if (node.nodeType === 1) {
        below = visit(node, at.frame, at.depth);
        if (node.tagName === "IFRAME" || node.tagName === "FRAME") {
          var inner = null;
          try { inner = node.contentDocument; } catch (refused) { inner = null; }
          if (inner && inner.documentElement) {
            var nested = {
              element: node,
              document: inner,
              href: String(inner.location.href),
              parent: at.frame.record,
              name: at.frame.name + "." + frameOrdinal(node)
            };
            walk(inner.documentElement, { name: nested.name, record: nested }, below);
          }
        }
      }
      // The shadow root's children, then the node's own — counted, and only as many queued as
      // the bound has room for, last first so they are visited in order.
      var shadow = node.shadowRoot ? node.shadowRoot.children : null;
      var light = node.children || null;
      var inShadow = shadow ? shadow.length : 0;
      var total = inShadow + (light ? light.length : 0);
      var room = Math.max(0, limits.nodes - queued);
      if (total > room) { cut = true; }
      for (var at2 = Math.min(total, room) - 1; at2 >= 0; at2 -= 1) {
        enqueue(stack, at2 < inShadow ? shadow[at2] : light[at2 - inShadow], below, at.frame);
      }
    }
  }

  function fingerprintOf(element, frame) {
    return frame + "|" + element.tagName.toLowerCase() + "|" + roleOf(element) + "|"
      + nameOf(element);
  }

  // **Whether a frame is still the document the read saw**: each frame up to the top still
  // attached where it was, still holding that document, and still at its address.
  function frameStands(record) {
    for (var at = record; at; at = at.parent) {
      if (at.parent === null) {
        if (at.document !== document || String(location.href) !== at.href) { return false; }
      } else if (!at.element.isConnected || at.element.contentDocument !== at.document
          || !at.document.defaultView || String(at.document.location.href) !== at.href) {
        return false;
      }
    }
    return true;
  }

  // **Whether a kept element is still the one frozen**: the node itself, still in its document,
  // its frame standing, shown, looking as it did, and going where it went. Answers what differs,
  // or null.
  // **What 0.5.0 promises of the target** (BMI §6, the narrowed contract): the kept node itself,
  // connected, in the document its frame held at the read, visible as the browser says, its tag,
  // role and name unchanged, going where it went (its link) and owned by the form it was owned by.
  // What a page draws over it, slots, motion and how the page reacts are outside it.
  function visibleNow(element) {
    return typeof element.checkVisibility === "function"
      ? element.checkVisibility({ visibilityProperty: true, opacityProperty: true }) : shown(element);
  }
  function whatDiffers(kept) {
    var element = kept.element;
    if (!element.isConnected || element.ownerDocument !== kept.frame.document) { return "gone"; }
    if (!frameStands(kept.frame)) { return "frame"; }
    if (!visibleNow(element)) { return "hidden"; }
    if (fingerprintOf(element, kept.frame.name) !== kept.fingerprint) { return "look"; }
    if (linkOf(element) !== kept.link) { return "link"; }
    if (formOf(element) !== kept.form) { return "form"; }
    return null;
  }

  function keep(element, frame, fingerprint) {
    return {
      element: element,
      frame: frame.record,
      fingerprint: fingerprint,
      link: linkOf(element),
      form: formOf(element),
      settings: formSettings(formOf(element))
    };
  }

  function remember(order, map, kept, token, room) {
    map[token] = kept;
    order.push(token);
    while (order.length > room) {
      delete map[order.shift()];
    }
  }

  function said(answer) {
    var href = String(location.href);
    answer.url = cutAt(href, limits.address);
    answer.title = clip(document.title, limits.label);
    return JSON.stringify(answer);
  }

  // A refusal: its word, and what the script found — said for the record, never acted on.
  function refuse(why, because) {
    return said({ kind: "refused", why: why, because: because || why });
  }

  // **The page's text, read from its rendered text nodes** — never `innerText` whole: the walk
  // stops at the bound, a hidden subtree is not read, and a block or a line break starts a line.
  function readText(root) {
    var parts = [];
    var length = 0;
    var lastBlock = null;
    var facts = new Map();
    var view = document.defaultView;
    function factsOf(element) {
      var known = facts.get(element);
      if (known) { return known; }
      var style = view.getComputedStyle(element);
      var display = style.display;
      known = {
        none: display === "none",
        hidden: style.visibility === "hidden" || style.visibility === "collapse",
        block: display !== "inline" && display !== "contents" && display.indexOf("inline") !== 0
      };
      facts.set(element, known);
      return known;
    }
    function blockOf(element) {
      for (var at = element; at && at !== root.parentElement; at = at.parentElement) {
        if (factsOf(at).block) { return at; }
      }
      return root;
    }
    var walked = 0;
    var walker = document.createTreeWalker(root, 5, {
      acceptNode: function (node) {
        if (node.nodeType !== 1) { return 1; }
        var tag = node.tagName;
        if (tag === "SCRIPT" || tag === "STYLE" || tag === "NOSCRIPT" || tag === "TEMPLATE") {
          return 2;
        }
        return factsOf(node).none ? 2 : 1;
      }
    });
    var node = walker.currentNode;
    while (node) {
      walked += 1;
      if (walked > limits.nodes) {
        cut = true;
        break;
      }
      if (node.nodeType === 1 && node.tagName === "BR") {
        parts.push("\n");
        lastBlock = null;
      } else if (node.nodeType === 3 && node.parentElement && !factsOf(node.parentElement).hidden) {
        // Whitespace is collapsed to one space and kept: between two inline runs it is the space
        // the page shows ("Hello world", never "Helloworld"); a line's ends are trimmed below.
        var value = node.nodeValue;
        if (value.length > limits.text * 4) { cut = true; }
        var words = (value.length > limits.text * 4 ? cutAt(value, limits.text * 4) : value)
          .replace(/\s+/g, " ");
        var block = blockOf(node.parentElement);
        if (lastBlock !== null && block !== lastBlock) {
          parts.push("\n");
          length += 1;
        }
        lastBlock = block;
        if (length + words.length > limits.text) {
          parts.push(cutAt(words, Math.max(0, limits.text - length)));
          length = limits.text;
          cut = true;
          break;
        }
        parts.push(words);
        length += words.length;
      }
      node = walker.nextNode();
    }
    return parts.join("").split("\n").map(function (line) {
      return line.replace(/ {2,}/g, " ").trim();
    })
      .filter(function (line) { return line; }).join("\n");
  }

  if (request.kind === "read") {
    // The address and the title are charged first: they are always said.
    var answer = { kind: "read", elements: [] };
    if (String(location.href).length > limits.address) { cut = true; }
    spend(cutAt(String(location.href), limits.address));
    spend(clip(document.title, limits.label));
    walk(document.documentElement, { name: "0", record: top }, 0);
    var token = mint();
    var named = {};
    for (var at = 0; at < candidates.length; at += 1) {
      var candidate = candidates[at];
      if (!shown(candidate.element)) { continue; }
      if (answer.elements.length >= limits.elements) { cut = true; break; }
      var fingerprint = fingerprintOf(candidate.element, candidate.frame.name);
      var item = {
        element: "e" + (at + 1),
        role: roleOf(candidate.element),
        name: nameOf(candidate.element),
        value: valueOf(candidate.element),
        frame: candidate.frame.name,
        fingerprint: fingerprint
      };
      if (!spend(item)) { break; }
      answer.elements.push(item);
      named[item.element] = keep(candidate.element, candidate.frame, fingerprint);
    }
    if (request.mode === "outline") {
      answer.outline = [];
      for (var line = 0; line < outline.length; line += 1) {
        if (!spend(outline[line])) { break; }
        answer.outline.push(outline[line]);
      }
    } else {
      var text = document.body ? readText(document.body) : "";
      if (!spend(text)) {
        // What is left of the budget, at the most a character can cost.
        text = cutAt(text, Math.max(0, Math.floor((budget - 8) / 6)));
        cut = true;
        spend(text);
      }
      answer.text = text;
    }
    remember(store.readOrder, store.reads, { href: top.href, named: named }, token, READS_KEPT);
    answer.read = token;
    answer.truncated = cut;
    return said(answer);
  }

  // **The part of `element` the person can see, in the top viewport's CSS pixels** (BMI §6, the
  // narrowed contract): [left, top, right, bottom], or the refusal word. Only what can be
  // established cheaply is offered: the element visible as the browser says (`checkVisibility`);
  // its box cut by its frame's viewport; one hit test at the centre, which must hit the element
  // (or what it holds) — anything else there is `obscured`; then out through each frame, which must
  // itself be visible, and whose element and every ancestor (a shadow host's included) are placed
  // by no transform but a positive axis-aligned scale and a translation — a rotation, a skew, a
  // negative or 3-D scale, the `rotate` property or a motion path anywhere there, or a slot on the
  // way, is `not_supported`; mapped by the frame's box and scale, cut by the frame's content box
  // and its viewport, and its centre must hit the frame element. Fully out of view: `not_visible`.
  var COMPOSED_DEPTH = 1024;
  // A computed value's components, split on whitespace outside parentheses: `calc(50% + 10px)`
  // is one component, never three.
  function components(value) {
    var parts = [];
    var depth = 0;
    var part = "";
    for (var at = 0; at < value.length; at += 1) {
      var unit = value.charAt(at);
      if (unit === "(") { depth += 1; }
      if (unit === ")") { depth = Math.max(0, depth - 1); }
      if (depth === 0 && /\s/.test(unit)) {
        if (part) { parts.push(part); }
        part = "";
      } else {
        part += unit;
      }
    }
    if (part) { parts.push(part); }
    return parts;
  }
  function plainlyPlaced(view, node) {
    var style = view.getComputedStyle(node);
    if (style.rotate && style.rotate !== "none") { return false; }
    if (style.offsetPath && style.offsetPath !== "none") { return false; }
    if (style.scale && style.scale !== "none") {
      var scales = components(style.scale).map(parseFloat);
      if (scales.some(function (each) { return !(each > 0); })) { return false; }
      if (scales.length > 2 && scales[2] !== 1) { return false; }
    }
    if (style.translate && style.translate !== "none") {
      // A depth is a length, and only a zero one keeps the frame flat.
      var moves = components(style.translate);
      if (moves.length > 2 && parseFloat(moves[2]) !== 0) { return false; }
    }
    if (!style.transform || style.transform === "none") { return true; }
    var matrix = new view.DOMMatrixReadOnly(style.transform);
    return matrix.is2D && matrix.b === 0 && matrix.c === 0 && matrix.a > 0 && matrix.d > 0;
  }
  // `node` and every ancestor in its document placed plainly and reached through no slot, or false.
  function plainAncestry(node) {
    var view = node.ownerDocument.defaultView;
    var depth = 0;
    for (var at = node; at; ) {
      depth += 1;
      if (depth > COMPOSED_DEPTH) { return false; }
      if (at.nodeType === 1) {
        if (at.assignedSlot) { return false; }
        if (!plainlyPlaced(view, at)) { return false; }
      }
      if (at.parentElement) {
        at = at.parentElement;
      } else {
        var root = at.getRootNode ? at.getRootNode() : null;
        at = root && root.host ? root.host : null;
      }
    }
    return true;
  }
  // Whether `element`, or anything it is drawn inside in its document — through shadow roots to
  // their hosts — is placed through a slot. Past the bound it is said to be (refused).
  function slotted(element) {
    var depth = 0;
    for (var at = element; at; ) {
      depth += 1;
      if (depth > COMPOSED_DEPTH) { return true; }
      if (at.assignedSlot) { return true; }
      if (at.parentElement) {
        at = at.parentElement;
      } else {
        var root = at.getRootNode ? at.getRootNode() : null;
        at = root && root.host ? root.host : null;
      }
    }
    return false;
  }
  function hitAtCentre(node, box) {
    var root = node.getRootNode ? node.getRootNode() : node.ownerDocument;
    if (!root.elementFromPoint) { root = node.ownerDocument; }
    var hit = root.elementFromPoint((box[0] + box[2]) / 2, (box[1] + box[3]) / 2);
    return hit !== null && (hit === node || node.contains(hit));
  }
  function visibleBox(element) {
    if (typeof element.checkVisibility !== "function") { return "not_supported"; }
    if (slotted(element)) { return "not_supported"; }
    if (!visibleNow(element) || element.getClientRects().length === 0) { return "not_visible"; }
    var r = element.getBoundingClientRect();
    var view = element.ownerDocument.defaultView;
    var box = intersect([r.left, r.top, r.right, r.bottom], [0, 0, view.innerWidth, view.innerHeight]);
    if (box[2] - box[0] < 1 || box[3] - box[1] < 1) { return "not_visible"; }
    if (!hitAtCentre(element, box)) { return "obscured"; }
    while (view.frameElement) {
      var frame = view.frameElement;
      if (!visibleNow(frame)) { return "not_visible"; }
      if (!plainAncestry(frame) || !frame.offsetWidth || !frame.offsetHeight) { return "not_supported"; }
      var outer = frame.getBoundingClientRect();
      var sx = outer.width / frame.offsetWidth;
      var sy = outer.height / frame.offsetHeight;
      var style = frame.ownerDocument.defaultView.getComputedStyle(frame);
      var x = outer.left + (frame.clientLeft + parseFloat(style.paddingLeft || "0")) * sx;
      var y = outer.top + (frame.clientTop + parseFloat(style.paddingTop || "0")) * sy;
      box = [x + box[0] * sx, y + box[1] * sy, x + box[2] * sx, y + box[3] * sy];
      box = intersect(box, [x, y, x + frame.clientWidth * sx, y + frame.clientHeight * sy]);
      view = frame.ownerDocument.defaultView;
      box = intersect(box, [0, 0, view.innerWidth, view.innerHeight]);
      if (box[2] - box[0] < 1 || box[3] - box[1] < 1) { return "not_visible"; }
      if (!hitAtCentre(frame, box)) { return "obscured"; }
    }
    return box;
  }
  function intersect(box, other) {
    return [Math.max(box[0], other[0]), Math.max(box[1], other[1]),
      Math.min(box[2], other[2]), Math.min(box[3], other[3])];
  }

  // **An act, a proposal's preparation and its check**: the element is the node the read or the
  // proposal kept, in this document, still the same — or nothing is done. The page's address is
  // the read's, checked here in the task that acts.
  var kept = null;
  if (request.pin) {
    kept = store.pins[request.pin] || null;
    if (!kept) { return refuse("page_changed", "no_kept_element"); }
  } else {
    var read = store.reads[request.read];
    if (!read) { return refuse("page_changed", "no_kept_read"); }
    if (read.href !== String(location.href)) { return refuse("page_changed", "address"); }
    kept = read.named[request.element] || null;
    if (!kept) { return refuse("no_such_element"); }
    if (kept.fingerprint !== request.fingerprint) {
      return refuse("page_changed", "fingerprint");
    }
  }
  var differs = whatDiffers(kept);
  if (differs) {
    return refuse("page_changed", differs);
  }
  var element = kept.element;

  if (request.kind === "locate") {
    if (request.scroll) {
      element.scrollIntoView({ block: "center", inline: "center" });
    }
    // Folio's submit proposed for anything but a field a form owns is refused before any card: a
    // submit control's own click is the one road (BMI §6).
    if (request.submit && !submitsAsField(element)) { return refuse("not_supported", "not_a_field"); }
    var box = visibleBox(element);
    if (typeof box === "string") { return refuse(box, box); }
    var pin = request.pin;
    if (!pin) {
      pin = mint();
      remember(store.pinOrder, store.pins, kept, pin, PINS_KEPT);
    }
    return said({
      kind: "located",
      pin: pin,
      role: roleOf(element),
      name: nameOf(element),
      rect: [box[0], box[1], box[2] - box[0], box[3] - box[1]],
      viewport: [window.innerWidth, window.innerHeight]
    });
  }

  var realm = element.ownerDocument.defaultView;
  // **Folio's submit follows an act on a field a form owns, and nothing else**: a submit control
  // is acted on by its own click alone (the browser's submission with that submitter is the one);
  // a button, a reset or anything else is not sent. Refused before anything is done.
  if (request.submit && !submitsAsField(element)) {
    return refuse("not_supported", "not_a_field");
  }
  // **Where the act lands, checked in the task that acts** (BMI §6): the element is in view —
  // brought there, for an agent's own act; a proposal's is where its card showed it, unmoved — and
  // its centre hits it, through every frame, or nothing is done.
  if (!request.pin) {
    element.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
  }
  var landing = visibleBox(element);
  if (typeof landing === "string") { return refuse(landing, landing); }
  var typed = request.text === null || request.text === undefined ? "" : String(request.text);
  if (request.action === "click") {
    element.click();
  } else if (request.action === "type") {
    if (element.tagName === "INPUT" || element.tagName === "TEXTAREA") {
      var proto = element.tagName === "INPUT" ? realm.HTMLInputElement.prototype
        : realm.HTMLTextAreaElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(element, typed);
      element.dispatchEvent(new realm.InputEvent("input",
        { bubbles: true, inputType: "insertText", data: typed }));
      element.dispatchEvent(new realm.Event("change", { bubbles: true }));
    } else if (element.isContentEditable) {
      element.focus();
      var selection = realm.getSelection();
      var range = element.ownerDocument.createRange();
      range.selectNodeContents(element);
      selection.removeAllRanges();
      selection.addRange(range);
      element.ownerDocument.execCommand("insertText", false, typed);
    } else {
      return refuse("no_such_element");
    }
  } else if (request.action === "select") {
    if (element.tagName !== "SELECT") {
      return refuse("no_such_element");
    }
    var chosen = null;
    for (var each = 0; each < element.options.length; each += 1) {
      var option = element.options[each];
      if (option.value === typed || clip(option.label || option.textContent, limits.label) === typed) {
        chosen = option;
        break;
      }
    }
    if (!chosen) {
      return refuse("no_such_element");
    }
    chosen.selected = true;
    element.dispatchEvent(new realm.Event("input", { bubbles: true }));
    element.dispatchEvent(new realm.Event("change", { bubbles: true }));
  }
  if (request.submit) {
    // A field's form, sent by Folio with no submitter — after the page's own handlers ran on the
    // events above, in this task, the form looked up again and its own four settings compared one
    // by one with the read's. (Only a field a form owns is sent this way: anything else is
    // refused above.)
    var form = formOf(element);
    if (form !== kept.form || !sameSettings(formSettings(form), kept.settings)) {
      return refuse("page_changed", "form");
    }
    realm.HTMLFormElement.prototype.requestSubmit.call(form);
  }
  return said({ kind: "acted" });
})
