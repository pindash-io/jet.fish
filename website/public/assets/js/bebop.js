import init, { Terminal } from "/assets/term/term.js?v=3";

await init();

(() => {
  "use strict";

  var host = document.getElementById("vttyHost");
  var form = document.getElementById("bbForm");
  var input = document.getElementById("bbInput");
  if (!host || !form || !input) return;

  // Connecting status line, shown above the terminal until it settles.
  var reduce = false;
  try {
    reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  } catch (error) {}

  var line = document.createElement("div");
  line.className = "bs-linkline";
  line.setAttribute("aria-hidden", "true");
  var bars = document.createElement("span");
  bars.className = "link-bars";
  bars.textContent = "▁▁▁";
  var state = document.createElement("span");
  state.className = "link-state";
  state.textContent = "connecting";
  line.appendChild(bars);
  line.appendChild(document.createTextNode("  "));
  line.appendChild(state);

  var connected = false;
  var lineLive = true;
  var connect = () => {
    if (connected) return;
    connected = true;
    bars.textContent = "▂▄▆";
    state.textContent = "connected";
    line.classList.add("is-connected");
  };
  var frames = ["▂▁▁", "▂▄▁", "▂▄▆"];
  var fi = 0;
  var step = () => {
    if (connected) return;
    if (fi < frames.length) {
      bars.textContent = frames[fi];
      fi += 1;
      setTimeout(step, 150);
    } else {
      connect();
    }
  };

  var term = new Terminal();
  var gridCols = 0;
  var gridRows = 0;
  var history = [];

  var sgr = (code) => "\x1b[" + code + "m";
  var RESET = sgr("0");
  var BOLD = sgr("1");
  var red = sgr("38;2;227;91;79");

  var light = false;
  var amber = sgr("38;2;156;131;95");
  var cyan = sgr("38;2;119;231;255");
  var muted = sgr("38;2;143;163;177");

  var applyTheme = () => {
    light = document.documentElement.dataset.theme === "light";
    term.set_color_scheme(light ? 2 : 1);
    amber = sgr("38;2;" + (light ? "122;100;69" : "156;131;95"));
    cyan = sgr("38;2;" + (light ? "0;140;170" : "119;231;255"));
    muted = sgr("38;2;" + (light ? "92;113;128" : "143;163;177"));
  };

  applyTheme();

  var feed = (text) => term.feed(text);
  var render = () => {
    host.innerHTML = term.render();
    var termEl = host.firstElementChild;
    if (termEl && lineLive) host.insertBefore(line, termEl);
  };

  var prompt = () => cyan + "jet@bebop" + RESET + " " + muted + "~" + RESET + " " + amber + "❯" + RESET;

  var intro = () => {
    feed(amber + "SESSION" + RESET + " / 2071.04.03\n");
    var meta = document.querySelector('meta[name="jetfish-version"]');
    var ver = meta ? meta.content : "0.1.0";
    feed(cyan + "jet.fish" + RESET + " v" + ver + " / demo session\n");
    feed("\n");
    var cmds = ["help", "stack", "features", "theme", "clear"];
    feed(muted + "try " + RESET + cmds.map((c) => amber + c + RESET).join(muted + ", " + RESET) + "\n");
  };

  var help = () => {
    var row = (key, description) => "  " + amber + BOLD + key.padEnd(11) + RESET + muted + description + RESET;
    feed(row("stack", "pipeline tree (Event, PTY & Window -> Protocol I/O -> Layout & Grid -> Rasterization)") + "\n");
    feed(row("features", "what works today") + "\n");
    feed(row("theme", "preview the base16 + CIELAB xterm-256 cube") + "\n");
    feed(row("clear", "reset console") + "\n");
  };

  var stack = () => {
    var items = [
      ["Event, PTY & Window", "Calloop + rustix + winit", "PTY I/O, timers, wake throttling, termios, process control, windows, input"],
      ["Protocol I/O", "vtty + fearless_simd", "#![forbid(unsafe_code)], no_std by default, zero-alloc hot path"],
      ["Layout & Grid", "Parley + Skrifa + ICU4X + vtty_width", "row shaping, wrapping, wide CJK, emoji, grapheme clusters"],
      ["Rasterization", "Glifo + Vello CPU -> wgpu", "SIMD rasterization into paged atlas slots"]
    ];
    items.forEach((item, index) => {
      var last = index === items.length - 1;
      feed("  " + muted + (last ? "└─ " : "├─ ") + RESET + BOLD + item[0].padEnd(20) + RESET + cyan + item[1] + RESET + "\n");
      feed("  " + muted + (last ? "      " : "│     ") + RESET + muted + item[2] + RESET + "\n");
    });
  };

  var features = () => {
    var feature = (key, description) => "  " + amber + BOLD + "- " + key + RESET + muted + description + RESET;
    feed(feature("Windows, tabs, and splits:", " multiple surfaces on one wgpu context") + "\n");
    feed(feature("Shell integration:", " OSC 133 prompt/command markers, OSC 7 working directory") + "\n");
    feed(feature("Input:", " kitty keyboard protocol, bracketed paste, mouse tracking, focus reporting") + "\n");
    feed(feature("VT/xterm emulation:", " scroll regions, margins, alt screen, DEC 2026 synchronized output") + "\n");
    feed(feature("Inline images:", " Sixel, kitty graphics, iTerm2") + "\n");
    feed(feature("OSC controls:", " hyperlinks (OSC 8), clipboard (OSC 52), notifications (OSC 9/99/777)") + "\n");
    feed(feature("Unicode:", " wide CJK, emoji, grapheme clusters (ICU4X + vtty_width)") + "\n");
    feed(feature("Programming ligatures:", " liga/calt, split at selection and SGR boundaries") + "\n");
    feed(feature("Themes:", " base16 and xterm-256 with a CIELAB-derived 6x6x6 cube") + "\n");
  };

  var theme = () => {
    feed("  " + muted + "base16 anchors" + RESET + " " + cyan + "->" + RESET + " " + muted + "CIELAB interpolation" + RESET + " " + cyan + "->" + RESET + " " + muted + "6x6x6 xterm-256 cube" + RESET + "\n");
    var out = "";
    for (var r = 0; r < 6; r += 1) {
      out += "  ";
      for (var g = 0; g < 6; g += 1) {
        for (var b = 0; b < 6; b += 1) {
          out += sgr("38;5;" + (16 + r * 36 + g * 6 + b)) + "█";
        }
      }
      out += RESET + "\n";
    }
    feed(out);
  };

  var run = (command) => {
    var name = command.trim().toLowerCase().split(/\s+/)[0];
    switch (name) {
      case "help": help(); break;
      case "stack": stack(); break;
      case "features": features(); break;
      case "theme": theme(); break;
      case "clear": term.clear(); intro(); lineLive = false; line.remove(); break;
      case "": break;
      default: feed(red + "command not found: " + RESET + command + "\n");
    }
  };

  var runCommand = (command) => {
    feed(prompt() + " " + amber + command + RESET + "\n");
    run(command);
  };

  var cellSize = () => {
    var probe = document.createElement("span");
    probe.className = "vtty-probe";
    probe.textContent = "0000000000";
    host.appendChild(probe);
    var rect = probe.getBoundingClientRect();
    host.removeChild(probe);
    var w = (rect.width || 84) / 10;
    var h = rect.height || 16.8;
    document.documentElement.style.setProperty("--vtty-cell-w", w + "px");
    document.documentElement.style.setProperty("--vtty-cell-h", h + "px");
    return { w: w, h: h };
  };

  var fit = () => {
    var cell = cellSize();
    var style = getComputedStyle(host);
    var pw = parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
    var cols = Math.max(1, Math.floor((host.clientWidth - pw) / cell.w));
    var ph = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
    var rows = Math.max(1, Math.floor((host.clientHeight - ph) / cell.h));
    if (cols === gridCols && rows === gridRows) return;
    gridCols = cols;
    gridRows = rows;
    term.resize(cols, rows);
  };

  if (document.fonts && document.fonts.ready) {
    var metricsSynced = false;
    var syncMetrics = () => {
      if (metricsSynced) return;
      metricsSynced = true;
      fit();
      render();
    };
    document.fonts.ready.then(syncMetrics);
    if (document.fonts.addEventListener) {
      document.fonts.addEventListener("loadingdone", syncMetrics);
    }
  }

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    var command = input.value.trim();
    input.value = "";
    runCommand(command);
    history.push(command);
    render();
    host.scrollTop = host.scrollHeight;
    input.focus();
  });

  host.addEventListener("click", () => input.focus());

  window.addEventListener("jetfish:download", (event) => {
    var atBottom = host.scrollHeight - host.scrollTop - host.clientHeight < 8;
    feed(amber + "download" + RESET + " " + (event.detail || "") + " / demo\n");
    render();
    if (atBottom) {
      host.scrollTop = host.scrollHeight;
    }
  });

  window.addEventListener("jetfish:theme", () => {
    applyTheme();
    term.clear();
    intro();
    history.forEach((command) => runCommand(command));
    render();
    host.scrollTop = host.scrollHeight;
  });

  var refitScheduled = false;
  var refit = () => {
    if (refitScheduled) return;
    refitScheduled = true;
    requestAnimationFrame(() => {
      refitScheduled = false;
      fit();
      render();
    });
  };
  window.addEventListener("resize", refit);
  if (typeof ResizeObserver !== "undefined") {
    new ResizeObserver(refit).observe(host);
  }

  fit();
  intro();
  render();
  if (reduce) {
    connect();
  } else {
    setTimeout(step, 160);
  }
})();
