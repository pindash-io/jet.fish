(function () {
  "use strict";

  var host = document.getElementById("vttyHost");
  var form = document.getElementById("bbForm");
  var input = document.getElementById("bbInput");
  if (!host || !form || !input) return;

  var term = document.createElement("pre");
  term.className = "term";
  host.replaceChildren(term);

  var history = [];
  var ESC = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" };
  var esc = function (value) { return String(value).replace(/[&<>"]/g, function (ch) { return ESC[ch]; }); };
  var span = function (cls, text) { return '<span class="' + cls + '">' + esc(text) + "</span>"; };
  var cyan = function (text) { return span("cyan", text); };
  var amber = function (text) { return span("amber", text); };
  var muted = function (text) { return span("muted", text); };
  var red = function (text) { return span("red", text); };
  var bold = function (text) { return '<span class="bold">' + esc(text) + "</span>"; };
  var cmd = function (text) { return span("cmd", text); };

  var prompt = function () {
    return cyan("jet@bebop") + " " + muted("~") + " " + amber("❯");
  };

  var intro = function () {
    return [
      amber("SESSION") + " / 2071.04.03",
      cyan("jet.fish") + " v0.1.0-alpha / demo session"
    ];
  };

  // The xterm-256 color cube, colors 16..231, as a 6x6x6 swatch grid.
  var cube = function () {
    var levels = [0, 95, 135, 175, 215, 255];
    var rows = [];
    for (var r = 0; r < 6; r += 1) {
      var cells = [];
      for (var g = 0; g < 6; g += 1) {
        for (var b = 0; b < 6; b += 1) {
          cells.push('<i style="background:rgb(' + levels[r] + ',' + levels[g] + ',' + levels[b] + ')"></i>');
        }
      }
      rows.push('<div class="cube-row">' + cells.join("") + "</div>");
    }
    return '<div class="term-cube">' + rows.join("") + "</div>";
  };

  var mock = function (command) {
    var name = command.trim().toLowerCase().split(/\s+/)[0];
    if (name === "help") {
      var row = function (key, description) {
        return "  " + cmd(key.padEnd(11)) + muted(description);
      };
      return [
        row("stack", "pipeline tree (Protocol I/O -> Layout & Grid -> Rasterization)"),
        row("features", "what works today"),
        row("theme", "preview CIELAB-derived xterm-256 cube"),
        row("clear", "reset console")
      ];
    }
    if (name === "stack") {
      var items = [
        ["Event & PTY", "Calloop + rustix", "PTY I/O, timers, wake throttling, termios, process control"],
        ["Protocol I/O", "vtty + fearless_simd", "#![forbid(unsafe_code)], no_std by default, zero-alloc hot path"],
        ["Layout & Grid", "Parley + Skrifa + ICU4X + vtty_width", "row shaping, wrapping, wide CJK, emoji, grapheme clusters"],
        ["Rasterization", "Glifo + Vello CPU -> wgpu", "SIMD rasterization into paged atlas slots"]
      ];
      var lines = [cyan("jet.fish")];
      items.forEach(function (item, index) {
        var last = index === items.length - 1;
        lines.push(muted(last ? "└─ " : "├─ ") + bold(item[0].padEnd(19)) + cyan(item[1]));
        lines.push(muted(last ? "   └─ " : "│  └─ ") + muted(item[2]));
      });
      return lines;
    }
    if (name === "features") {
      var feature = function (key, description) {
        return "  " + cmd("- " + key) + muted(description);
      };
      return [
        feature("VT/xterm:", " scroll regions, margins, alt screen, DEC 2026 synchronized output"),
        feature("Images:", " Sixel, kitty graphics, iTerm2"),
        feature("Ligatures:", " liga/calt, split at selection and SGR boundaries"),
        feature("Unicode:", " wide CJK, emoji, grapheme clusters (ICU4X + vtty_width)"),
        feature("Themes:", " base16 and xterm-256 with a CIELAB-derived 6x6x6 cube"),
        feature("Surfaces:", " windows, tabs, and splits on one wgpu context"),
        feature("Shell & OSC:", " OSC 133 markers, OSC 7 cwd, OSC 8/52, OSC 9/99/777"),
        feature("Input:", " kitty keyboard protocol, bracketed paste, mouse tracking, focus reporting")
      ];
    }
    if (name === "theme") {
      return [
        muted("base16 anchors") + " " + cyan("->") + " " + muted("CIELAB interpolation") + " " + cyan("->") + " " + muted("6x6x6 xterm-256 cube"),
        cube()
      ];
    }
    if (name === "clear") return ["__clear__"];
    if (!name) return [];
    return [red("command not found:") + " " + esc(command)];
  };

  var render = function () {
    var lines = intro();
    if (!history.length) {
      lines.push(
        "",
        muted("try ") + cmd("help") + muted(", ") + cmd("stack") + muted(", or ") + cmd("theme")
      );
    }
    history.forEach(function (entry) { lines = lines.concat(entry); });
    term.innerHTML = lines.join("\n");
    host.scrollTop = host.scrollHeight;
  };

  var push = function (command) {
    if (command === "__clear__") {
      history.length = 0;
      render();
      return;
    }
    var result = mock(command);
    if (result[0] === "__clear__") {
      history.length = 0;
      render();
      return;
    }
    history.push([prompt() + " " + cmd(command)].concat(result));
    render();
  };

  var measure = function () {
    var probe = document.createElement("span");
    probe.className = "vtty-probe";
    probe.textContent = "0";
    host.appendChild(probe);
    var rect = probe.getBoundingClientRect();
    host.removeChild(probe);
    document.documentElement.style.setProperty("--vtty-cell-w", (rect.width || 8.4) + "px");
    document.documentElement.style.setProperty("--vtty-cell-h", (rect.height || 16.8) + "px");
  };

  /* font-display: swap means the first measure can land on the fallback.
     Re-measure once the webfonts settle so the grid matches the visible face. */
  if (document.fonts && document.fonts.ready) {
    var metricsSynced = false;
    var syncMetrics = function () {
      if (metricsSynced) return;
      metricsSynced = true;
      measure();
      render();
    };
    document.fonts.ready.then(syncMetrics);
    if (document.fonts.addEventListener) {
      document.fonts.addEventListener("loadingdone", syncMetrics);
    }
  }

  form.addEventListener("submit", function (event) {
    event.preventDefault();
    var command = input.value.trim();
    input.value = "";
    push(command || "");
    input.focus();
  });

  host.addEventListener("click", function () { input.focus(); });

  window.addEventListener("jetfish:download", function (event) {
    history.push([amber("download") + " " + esc(event.detail || "") + " / demo"]);
    render();
  });

  window.addEventListener("jetfish:theme", function () { render(); });

  render();
  measure();
})();
