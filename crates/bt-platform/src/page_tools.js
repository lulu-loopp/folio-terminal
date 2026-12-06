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

  function collapsed(text) {
    return String(text === null || text === undefined ? "" : text).replace(/\s+/g, " ").trim();
  }

  function clip(text, bound) {
    var said = collapsed(text);
    if (said.length > bound) {
      cut = true;
      return said.slice(0, bound);
    }
    return said;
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
    return ids.split(/\s+/).map(function (id) {
      var named = owner.getElementById(id);
      return named ? named.textContent : "";
    }).join(" ");
  }

  function nameOf(element) {
    var labelledby = element.getAttribute("aria-labelledby");
    if (labelledby) {
      var byIds = clip(textOfIds(element, labelledby), limits.label);
      if (byIds) { return byIds; }
    }
    var label = element.getAttribute("aria-label");
    if (label && collapsed(label)) { return clip(label, limits.label); }
    if (element.labels && element.labels.length) {
      var labels = Array.prototype.map.call(element.labels, function (each) {
        return each.textContent;
      }).join(" ");
      if (collapsed(labels)) { return clip(labels, limits.label); }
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
      if (collapsed(element.textContent)) { return clip(element.textContent, limits.label); }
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
  function formOf(element) {
    return element.form || (element.closest ? element.closest("form") : null) || null;
  }
  function sendsTo(form) {
    return form ? String(form.getAttribute("action") === null ? "" : form.action) + "|"
      + String(form.getAttribute("method") || "get").toLowerCase() : null;
  }
  function typeOf(element) {
    return element.tagName === "INPUT" || element.tagName === "BUTTON"
      ? String(element.getAttribute("type") || "").toLowerCase() + "|"
        + String(element.getAttribute("formaction") || "") : null;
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
          line = line.slice(0, limits.line);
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
      var children = [];
      if (node.shadowRoot) {
        Array.prototype.push.apply(children, node.shadowRoot.children);
      }
      if (node.children) {
        Array.prototype.push.apply(children, node.children);
      }
      // Queued last first, so they are visited in order; past the bound the rest are not queued.
      var room = Math.max(0, limits.nodes - queued);
      if (children.length > room) {
        cut = true;
        children = children.slice(0, room);
      }
      for (var at2 = children.length - 1; at2 >= 0; at2 -= 1) {
        enqueue(stack, children[at2], below, at.frame);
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
  function whatDiffers(kept) {
    var element = kept.element;
    if (!element.isConnected || element.ownerDocument !== kept.frame.document) { return "gone"; }
    if (!frameStands(kept.frame)) { return "frame"; }
    if (!shown(element)) { return "hidden"; }
    if (fingerprintOf(element, kept.frame.name) !== kept.fingerprint) { return "look"; }
    if (linkOf(element) !== kept.link) { return "link"; }
    if (formOf(element) !== kept.form || sendsTo(kept.form) !== kept.sends) { return "form"; }
    if (typeOf(element) !== kept.type) { return "type"; }
    return null;
  }

  function keep(element, frame, fingerprint) {
    var form = formOf(element);
    return {
      element: element,
      frame: frame.record,
      fingerprint: fingerprint,
      link: linkOf(element),
      form: form,
      sends: sendsTo(form),
      type: typeOf(element)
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
    answer.url = href.length > limits.address ? href.slice(0, limits.address) : href;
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
        var words = node.nodeValue.replace(/\s+/g, " ");
        if (words.trim()) {
          var block = blockOf(node.parentElement);
          if (lastBlock !== null && block !== lastBlock) {
            parts.push("\n");
            length += 1;
          }
          lastBlock = block;
          if (length + words.length > limits.text) {
            parts.push(words.slice(0, Math.max(0, limits.text - length)));
            length = limits.text;
            cut = true;
            break;
          }
          parts.push(words);
          length += words.length;
        }
      }
      node = walker.nextNode();
    }
    return parts.join("").split("\n").map(function (line) { return line.trim(); })
      .filter(function (line) { return line; }).join("\n");
  }

  if (request.kind === "read") {
    // The address and the title are charged first: they are always said.
    var answer = { kind: "read", elements: [] };
    if (String(location.href).length > limits.address) { cut = true; }
    spend(String(location.href).slice(0, limits.address));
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
        text = text.slice(0, Math.max(0, Math.floor((budget - 8) / 6)));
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
    var box = element.getBoundingClientRect();
    var left = box.left;
    var topEdge = box.top;
    var view = element.ownerDocument.defaultView;
    while (view && view.frameElement) {
      var outer = view.frameElement.getBoundingClientRect();
      left += outer.left;
      topEdge += outer.top;
      view = view.parent;
    }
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
      rect: [left, topEdge, box.width, box.height],
      viewport: [window.innerWidth, window.innerHeight]
    });
  }

  var realm = element.ownerDocument.defaultView;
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
      if (option.value === typed || collapsed(option.label || option.textContent) === typed) {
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
    var form = formOf(element);
    if (form) {
      if (form.requestSubmit) { form.requestSubmit(); } else { form.submit(); }
    }
  }
  return said({ kind: "acted" });
})
