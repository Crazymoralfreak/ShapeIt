// The browser side of `shapeit serve`: shows the frames the program draws,
// sends back the pointer and the keyboard, and keeps a mirror of the
// window's accessibility tree over the picture for assistive technologies
// and browser tests.
"use strict";

const secret = new URLSearchParams(location.search).get("s") || "";
const canvas = document.getElementById("frame");
const mirror = document.getElementById("mirror");
const status = document.getElementById("status");
const g = canvas.getContext("2d");
let socket = null;
let lastSize = "";

// Roles that may carry aria-valuetext.
const RANGES = new Set(["slider", "progressbar", "spinbutton", "scrollbar", "meter"]);

function send(message) {
  if (socket && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(message));
  }
}

function mods(e) {
  return { a: e.altKey, c: e.ctrlKey, s: e.shiftKey, m: e.metaKey };
}

function sendSize() {
  const w = Math.max(1, Math.round(innerWidth));
  const h = Math.max(1, Math.round(innerHeight));
  const dpr = devicePixelRatio || 1;
  const key = `${w}x${h}@${dpr}`;
  if (key !== lastSize) {
    lastSize = key;
    send({ t: "size", w, h, dpr });
  }
}

function connect() {
  const url = `ws://${location.host}/ws?s=${encodeURIComponent(secret)}`;
  socket = new WebSocket(url);
  socket.binaryType = "blob";
  socket.onopen = () => {
    status.textContent = "";
    lastSize = "";
    sendSize();
  };
  socket.onclose = () => {
    status.textContent = "ShapeIt is not running.";
    setTimeout(connect, 1000);
  };
  socket.onmessage = async (event) => {
    if (typeof event.data !== "string") {
      const bitmap = await createImageBitmap(event.data);
      if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
      }
      g.drawImage(bitmap, 0, 0);
      bitmap.close();
      return;
    }
    const message = JSON.parse(event.data);
    if (message.t === "tree") {
      showTree(message.nodes);
    } else if (message.t === "title") {
      document.title = message.s;
    } else if (message.t === "cursor") {
      document.getElementById("screen").style.cursor = message.c;
    } else if (message.t === "copy") {
      navigator.clipboard?.writeText(message.s).catch(() => {});
    } else if (message.t === "open") {
      window.open(message.url, "_blank", "noopener");
    }
  };
}

// The mirror: one element a node, at the node's place.
const tags = {
  button: "button", textbox: "input", textarea: "textarea", checkbox: "input",
  link: "a", heading: "h2",
};

function showTree(nodes) {
  const keep = new Set();
  for (const node of nodes) {
    keep.add(node.id);
    let el = document.getElementById(`n${node.id}`);
    const tag = tags[node.role] || "span";
    if (!el || el.dataset.role !== node.role) {
      el?.remove();
      el = document.createElement(tag);
      el.id = `n${node.id}`;
      el.dataset.role = node.role;
      el.dataset.node = node.id;
      if (tag === "button") el.type = "button";
      if (node.role === "checkbox") el.type = "checkbox";
      if (node.role === "textbox") el.type = "text";
      if (tag === "a") el.href = "#";
      if (!tags[node.role] && node.role !== "text") el.setAttribute("role", node.role);
      if (node.role === "textbox" || node.role === "textarea") {
        el.addEventListener("input", () => send({ t: "set", id: node.id, s: el.value }));
      }
      mirror.appendChild(el);
    }
    el.style.left = `${node.x}px`;
    el.style.top = `${node.y}px`;
    el.style.width = `${node.w}px`;
    el.style.height = `${node.h}px`;
    if (node.role === "text" || node.role === "heading") {
      el.textContent = node.name;
      el.removeAttribute("aria-label");
    } else if (node.name) {
      el.setAttribute("aria-label", node.name);
    } else {
      el.removeAttribute("aria-label");
    }
    // A toggled button is pressed; other roles that toggle are checked.
    el.removeAttribute("aria-pressed");
    el.removeAttribute("aria-checked");
    if (node.role === "checkbox") el.checked = !!node.checked;
    else if (node.checked !== undefined && node.role === "button") el.setAttribute("aria-pressed", String(node.checked));
    else if (node.checked !== undefined) el.setAttribute("aria-checked", String(node.checked));
    if (node.disabled) el.setAttribute("aria-disabled", "true");
    else el.removeAttribute("aria-disabled");
    if ((node.role === "textbox" || node.role === "textarea") && document.activeElement !== el) {
      el.value = node.value || "";
    }
    // Only range roles take a value text; a closed list shows its choice
    // as its content.
    el.removeAttribute("aria-valuetext");
    if (node.role === "combobox") {
      el.setAttribute("aria-expanded", "false");
      el.textContent = node.value || "";
    } else if (node.value !== undefined && RANGES.has(node.role)) {
      el.setAttribute("aria-valuetext", node.value);
    }
  }
  for (const el of [...mirror.children]) {
    if (!keep.has(el.dataset.node)) el.remove();
  }
}

// The pointer, wherever it is over the picture or the mirror.
const screen = document.getElementById("screen");
screen.addEventListener("pointermove", (e) => send({ t: "move", x: e.clientX, y: e.clientY }));
screen.addEventListener("pointerdown", (e) => {
  send({ t: "button", x: e.clientX, y: e.clientY, b: e.button, down: true, m: mods(e) });
  if (e.target.tagName !== "INPUT" && e.target.tagName !== "TEXTAREA") e.preventDefault();
});
screen.addEventListener("pointerup", (e) =>
  send({ t: "button", x: e.clientX, y: e.clientY, b: e.button, down: false, m: mods(e) }));
screen.addEventListener("pointerleave", () => send({ t: "leave" }));
screen.addEventListener("click", (e) => e.preventDefault());
screen.addEventListener("contextmenu", (e) => e.preventDefault());
screen.addEventListener("wheel", (e) => {
  const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? innerHeight : 1;
  send({ t: "wheel", dx: -e.deltaX * unit, dy: -e.deltaY * unit, m: mods(e) });
  e.preventDefault();
}, { passive: false });

// The keyboard. Typing into a mirror text field arrives as its new value;
// keys that do not type still go to the window.
function typingField(e) {
  const tag = e.target.tagName;
  return tag === "INPUT" && e.target.type === "text" || tag === "TEXTAREA";
}
for (const kind of ["keydown", "keyup"]) {
  addEventListener(kind, (e) => {
    const typing = typingField(e);
    if (typing && e.key.length === 1 && !e.ctrlKey && !e.metaKey) return;
    send({ t: "key", key: e.key, code: e.code, down: kind === "keydown", repeat: e.repeat, m: mods(e) });
    if (kind === "keydown" && !typing && e.key.length === 1 && !e.ctrlKey && !e.metaKey) {
      send({ t: "text", s: e.key });
    }
    if (!typing && !(e.ctrlKey && (e.key === "v" || e.key === "V"))) e.preventDefault();
  });
}
addEventListener("paste", (e) => {
  if (typingField(e)) return;
  send({ t: "paste", s: e.clipboardData.getData("text") });
  e.preventDefault();
});
addEventListener("resize", sendSize);
addEventListener("blur", () => send({ t: "blur" }));

connect();
