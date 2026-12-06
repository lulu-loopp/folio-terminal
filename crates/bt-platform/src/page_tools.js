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

  function clip(text, bound) {
    var said = String(text === null || text === undefined ? "" : text).replace(/\s+/g, " ").trim();
    return said.length > bound ? said.slice(0, bound) : said;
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
    var document = element.ownerDocument;
    return ids.split(/\s+/).map(function (id) {
      var named = document.getElementById(id);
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
    if (label && clip(label, limits.label)) { return clip(label, limits.label); }
    if (element.labels && element.labels.length) {
      var labels = Array.prototype.map.call(element.labels, function (each) {
        return each.textContent;
      }).join(" ");
      if (clip(labels, limits.label)) { return clip(labels, limits.label); }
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
      var text = clip(element.textContent, limits.label);
      if (text) { return text; }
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
    var style = element.ownerDocument.defaultView.getComputedStyle(element);
    return style.visibility !== "hidden" && style.display !== "none";
  }

  // The walk: the top document, the open shadow roots and the same-origin frames, in one order
  // that does not depend on what is shown — so an element keeps its number while a menu opens.
  var walked = 0;
  var cut = false;
  var candidates = [];
  var outline = [];

  function visit(element, frame, depth) {
    walked += 1;
    if (walked > limits.nodes) {
      cut = true;
      return depth;
    }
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
        if (outline.length < limits.outline) {
          var line = new Array(depth + 1).join("  ") + role;
          if (heading) { line += " " + (element.getAttribute("aria-level") || element.tagName.slice(1)); }
          var name = nameOf(element);
          if (name) { line += " \"" + name + "\""; }
          if (index > 0) { line += " [e" + index + "]"; }
          outline.push(line.slice(0, limits.line));
        } else {
          cut = true;
        }
        if (LANDMARKS[role]) { return depth + 1; }
      }
    }
    return depth;
  }

  function walk(root, frame, depth) {
    var stack = [{ node: root, depth: depth }];
    while (stack.length && walked <= limits.nodes) {
      var at = stack.pop();
      var node = at.node;
      var below = at.depth;
      if (node.nodeType === 1) {
        below = visit(node, frame, at.depth);
        if (node.tagName === "IFRAME" || node.tagName === "FRAME") {
          var inner = null;
          try { inner = node.contentDocument; } catch (refused) { inner = null; }
          if (inner && inner.documentElement) {
            walk(inner.documentElement, frame + "." + candidatesFrameIndex(node), below);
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
      for (var at2 = children.length - 1; at2 >= 0; at2 -= 1) {
        stack.push({ node: children[at2], depth: below });
      }
    }
    if (stack.length) { cut = true; }
  }

  var frames = [];
  function candidatesFrameIndex(frameElement) {
    var known = frames.indexOf(frameElement);
    if (known >= 0) { return known; }
    frames.push(frameElement);
    return frames.length - 1;
  }

  walk(document.documentElement, "0", 0);

  function fingerprintOf(candidate) {
    var element = candidate.element;
    return candidate.frame + "|" + element.tagName.toLowerCase() + "|" + roleOf(element) + "|"
      + nameOf(element);
  }

  function said(answer) {
    answer.url = String(location.href);
    answer.title = clip(document.title, limits.label);
    return JSON.stringify(answer);
  }

  if (request.kind === "read") {
    var elements = [];
    for (var at = 0; at < candidates.length; at += 1) {
      var candidate = candidates[at];
      if (!shown(candidate.element)) { continue; }
      if (elements.length >= limits.elements) { cut = true; break; }
      elements.push({
        element: "e" + (at + 1),
        role: roleOf(candidate.element),
        name: nameOf(candidate.element),
        value: valueOf(candidate.element),
        frame: candidate.frame,
        fingerprint: fingerprintOf(candidate)
      });
    }
    var answer = { kind: "read", elements: elements };
    if (request.mode === "outline") {
      answer.outline = outline;
    } else {
      var body = document.body ? document.body.innerText : "";
      if (body.length > limits.text) {
        body = body.slice(0, limits.text);
        cut = true;
      }
      answer.text = body;
    }
    answer.truncated = cut;
    return said(answer);
  }

  // An act and a proposal's preparation: the page must be the one the host checked, and the
  // element the one the read named — the same frame, tag, role and name — or nothing is done.
  if (String(location.href) !== request.href) {
    return said({ kind: "refused", why: "page_changed" });
  }
  var number = parseInt(String(request.element).slice(1), 10);
  var target = candidates[number - 1];
  if (!target) {
    return said({ kind: "refused", why: cut ? "page_changed" : "no_such_element" });
  }
  if (fingerprintOf(target) !== request.fingerprint || target.frame !== request.frame) {
    return said({ kind: "refused", why: "page_changed" });
  }
  var element = target.element;

  if (request.kind === "locate") {
    element.scrollIntoView({ block: "center", inline: "center" });
    var box = element.getBoundingClientRect();
    var left = box.left;
    var top = box.top;
    var view = element.ownerDocument.defaultView;
    while (view && view.frameElement) {
      var outer = view.frameElement.getBoundingClientRect();
      left += outer.left;
      top += outer.top;
      view = view.parent;
    }
    return said({
      kind: "located",
      role: roleOf(element),
      name: nameOf(element),
      rect: [left, top, box.width, box.height],
      viewport: [window.innerWidth, window.innerHeight]
    });
  }

  var realm = element.ownerDocument.defaultView;
  var text = request.text === null || request.text === undefined ? "" : String(request.text);
  if (request.action === "click") {
    element.click();
  } else if (request.action === "type") {
    if (element.tagName === "INPUT" || element.tagName === "TEXTAREA") {
      var proto = element.tagName === "INPUT" ? realm.HTMLInputElement.prototype
        : realm.HTMLTextAreaElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(element, text);
      element.dispatchEvent(new realm.InputEvent("input",
        { bubbles: true, inputType: "insertText", data: text }));
      element.dispatchEvent(new realm.Event("change", { bubbles: true }));
    } else if (element.isContentEditable) {
      element.focus();
      var selection = realm.getSelection();
      var range = element.ownerDocument.createRange();
      range.selectNodeContents(element);
      selection.removeAllRanges();
      selection.addRange(range);
      element.ownerDocument.execCommand("insertText", false, text);
    } else {
      return said({ kind: "refused", why: "no_such_element" });
    }
  } else if (request.action === "select") {
    if (element.tagName !== "SELECT") {
      return said({ kind: "refused", why: "no_such_element" });
    }
    var chosen = null;
    for (var each = 0; each < element.options.length; each += 1) {
      var option = element.options[each];
      if (option.value === text || clip(option.label || option.textContent, limits.label) === text) {
        chosen = option;
        break;
      }
    }
    if (!chosen) {
      return said({ kind: "refused", why: "no_such_element" });
    }
    chosen.selected = true;
    element.dispatchEvent(new realm.Event("input", { bubbles: true }));
    element.dispatchEvent(new realm.Event("change", { bubbles: true }));
  }
  if (request.submit) {
    var form = element.form || element.closest("form");
    if (form) {
      if (form.requestSubmit) { form.requestSubmit(); } else { form.submit(); }
    }
  }
  return said({ kind: "acted" });
})
