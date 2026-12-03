(function () {
  "use strict";

  function el(tag, props) {
    var node = document.createElement(tag);
    for (var k in props || {}) {
      var v = props[k];
      if (v == null || v === false) continue;
      if (k === "class") node.className = v;
      else if (k === "text") node.textContent = v;
      else if (k.slice(0, 2) === "on" && typeof v === "function") {
        node.addEventListener(k.slice(2).toLowerCase(), v);
      } else {
        node.setAttribute(k, v === true ? "" : String(v));
      }
    }
    for (var i = 2; i < arguments.length; i++) append(node, arguments[i]);
    return node;
  }

  function append(parent, child) {
    if (child == null || child === false) return;
    if (Array.isArray(child)) child.forEach(function (c) { append(parent, c); });
    else if (child instanceof Node) parent.appendChild(child);
    else parent.appendChild(document.createTextNode(String(child)));
  }

  function notify(msg) {
    if (window.HerdrKit && window.HerdrKit.toast) {
      window.HerdrKit.toast(msg);
      return;
    }
    var old = document.querySelector(".standalone-toast");
    if (old) old.remove();
    var node = el("div", { class: "standalone-toast", role: "status", text: msg });
    document.body.appendChild(node);
    clearTimeout(notify._t);
    notify._t = setTimeout(function () { if (node.parentNode) node.remove(); }, 2200);
  }

  // ─── Data ────────────────────────────────────────────────────────────────
  var FINDER_FILES = [
    { id: "shot", icon: "🖼", name: "screenshot.png", size: "1.4 MB", dir: false },
    { id: "cfg", icon: "📄", name: "config.toml", size: "4.8 KB", dir: false },
    { id: "dir", icon: "📁", name: "dataset/", size: "182 MB · 3 files", dir: true },
    { id: "env", icon: "🔐", name: ".env.local", size: "1.2 KB", dir: false, secret: true },
  ];

  var HOSTS = [
    {
      id: "local",
      name: "Local",
      short: "LO",
      tag: "Mac",
      dot: "green",
      local: true,
      workspaces: [
        { id: "local-sheprd", name: "sheprd", path: "~/code/sheprd", active: true },
        { id: "local-site", name: "website", path: "~/code/website" },
      ],
    },
    {
      id: "build-box",
      name: "build-box",
      short: "BB",
      tag: "SSH",
      dot: "green",
      workspaces: [
        { id: "bb-sheprd", name: "sheprd · release", path: "~/code/sheprd" },
        { id: "bb-core", name: "herdr-core", path: "~/code/herdr-core" },
        { id: "bb-relay", name: "relay-bench", path: "~/code/relay-bench" },
        { id: "bb-docs", name: "docs-preview", path: "~/code/docs" },
      ],
    },
    {
      id: "gpu-runner",
      name: "gpu-runner",
      short: "GR",
      tag: "ts.net",
      dot: "green",
      workspaces: [
        { id: "gr-exp14", name: "trainer · exp-14", path: "/data/runs/exp-14" },
      ],
    },
    {
      id: "daytona-ml",
      name: "daytona-ml",
      short: "DM",
      tag: "Cloud",
      dot: "amber",
      workspaces: [
        { id: "dm-eval", name: "eval-harness", path: "/workspace/eval" },
      ],
    },
    {
      id: "staging-eu",
      name: "staging-eu",
      short: "EU",
      tag: "SSH",
      dot: "gray",
      offline: true,
      reason: "Paused",
      workspaces: [],
    },
  ];

  var remoteHosts = HOSTS.filter(function (h) { return !h.local; });

  function hostById(id) {
    for (var i = 0; i < HOSTS.length; i++) if (HOSTS[i].id === id) return HOSTS[i];
    return HOSTS[1];
  }

  function fmtSize(bytes) {
    if (!bytes && bytes !== 0) return "";
    if (bytes >= 1e9) return (bytes / 1e9).toFixed(1) + " GB";
    if (bytes >= 1e6) return (bytes / 1e6).toFixed(1) + " MB";
    if (bytes >= 1e3) return (bytes / 1e3).toFixed(1) + " KB";
    return bytes + " B";
  }

  // ─── Locked-in Picks + Final 3 Details ───────────────────────────────────
  var spec = {
    layout: "D2",
    after_drop: "inline_host_row",
    landing_dir: "~/sheprd-inbox",
    conflict: "keep_both",
    local_host: "hide_local",
    folders: "yes_tar",
    final_details: {
      progress_row: "worktree_row",
      clipboard: "click_copy",
      pill_cap: "cap_3",
    },
  };

  // ─── Live Playground State ───────────────────────────────────────────────
  var pg = {
    holdingDrag: true,
    liveDrag: false,
    collapsed: false,
    activeFile: FINDER_FILES[0],
    draggedFile: null,
    // Keyed by rowKey: either "host:<id>" or "ws:<wsId>"
    jobs: {},
    logs: [
      { cls: "", text: "# Ready. Drag a local file onto the Spaces sidebar to stream directly to a host or worktree." },
    ],
  };

  function rowKeyFor(hostId, wsId) {
    if (wsId && spec.final_details.progress_row === "worktree_row") {
      return "ws:" + wsId;
    }
    return "host:" + hostId;
  }

  function addLog(text, cls) {
    pg.logs.unshift({ text: text, cls: cls || "" });
    if (pg.logs.length > 6) pg.logs.pop();
  }

  function payloadFromEvent(ev) {
    if (ev && ev.dataTransfer && ev.dataTransfer.files && ev.dataTransfer.files.length) {
      var files = ev.dataTransfer.files;
      if (files.length === 1) {
        return { name: files[0].name, size: fmtSize(files[0].size) || "file", dir: false };
      }
      var total = 0;
      for (var i = 0; i < files.length; i++) total += files[i].size || 0;
      return { name: files.length + " files", size: fmtSize(total), dir: false };
    }
    return pg.draggedFile || pg.activeFile;
  }

  function autoRename(name) {
    var dot = name.lastIndexOf(".");
    if (dot > 0) return name.slice(0, dot) + " (2)" + name.slice(dot);
    if (name.endsWith("/")) return name.slice(0, -1) + " (2)/";
    return name + " (2)";
  }

  function runTransfer(opts) {
    var host = hostById(opts.hostId);
    if (host.offline) {
      notify(host.name + " is paused — resume it to drop files.");
      return;
    }
    var file = opts.file || pg.activeFile;
    var destDir = opts.destDir || "~/sheprd-inbox";
    var finalName = opts.conflict ? autoRename(file.name) : file.name;
    var fullPath = destDir.replace(/\/$/, "") + "/" + finalName;
    var key = rowKeyFor(opts.hostId, opts.wsId || null);

    pg.holdingDrag = false;
    pg.liveDrag = false;
    pg.draggedFile = null;

    var job = {
      key: key,
      hostId: opts.hostId,
      wsId: opts.wsId || null,
      fileName: finalName,
      origName: file.name,
      dir: !!file.dir,
      secret: !!file.secret,
      size: file.size,
      dest: fullPath,
      conflict: !!opts.conflict,
      shouldFail: !!opts.shouldFail,
      pct: 12,
      speed: file.dir ? "tar+zstd · 64 MB/s" : "58 MB/s",
      status: "running",
      timer: null,
    };

    if (pg.jobs[key] && pg.jobs[key].timer) clearInterval(pg.jobs[key].timer);
    pg.jobs[key] = job;
    addLog("→ Streaming " + file.name + " (" + file.size + ") to " + host.name + ":" + destDir + (file.dir ? " via tar | zstd" : ""), "");
    renderAll();

    job.timer = setInterval(function () {
      if (pg.jobs[key] !== job || job.status !== "running") {
        clearInterval(job.timer);
        return;
      }
      job.pct = Math.min(100, job.pct + 22);
      if (job.shouldFail && job.pct >= 56) {
        job.status = "error";
        job.speed = "SSH reset";
        clearInterval(job.timer);
        addLog("✕ " + host.name + ": SSH connection reset at 56% — cleaned up .sheprd-part", "err");
        renderAll();
        return;
      }
      if (job.pct >= 100) {
        job.status = "done";
        clearInterval(job.timer);
        var auto = spec.final_details.clipboard === "auto_copy";
        var note = (job.conflict ? " (renamed to avoid overwrite)" : "") + (job.secret ? " [mode 0600]" : "") + (auto ? " · copied to clipboard" : "");
        addLog("✓ " + host.name + ":" + job.dest + note, "ok");
        notify((auto ? "Copied " : "Sent ") + host.name + ":" + job.dest);
      }
      renderAll();
    }, 240);
  }

  // ─── Finder & Scenario Bars ──────────────────────────────────────────────
  function renderFinderBar() {
    var bar = document.getElementById("finder-bar");
    if (!bar) return;
    bar.textContent = "";

    bar.appendChild(el("span", { class: "finder-lbl", text: "Local Finder:" }));
    FINDER_FILES.forEach(function (f) {
      bar.appendChild(
        el("div", {
          class: "finder-chip" + (pg.activeFile.id === f.id ? " selected" : ""),
          draggable: "true",
          title: "Drag onto the Spaces sidebar below, or click to select",
          onClick: function () { pg.activeFile = f; renderAll(); },
          onDragstart: function (ev) {
            pg.activeFile = f;
            pg.draggedFile = f;
            if (ev.dataTransfer) {
              ev.dataTransfer.effectAllowed = "copy";
              ev.dataTransfer.setData("text/plain", f.name);
            }
            renderFinderBar();
          },
          onDragend: function () {
            pg.draggedFile = null;
            if (pg.liveDrag) { pg.liveDrag = false; renderMainWindow(); }
          },
        }, el("span", { text: f.icon }), el("span", { text: f.name }), el("span", { class: "sz", text: f.size }))
      );
    });

    bar.appendChild(
      el("div", { class: "finder-actions" },
        el("button", {
          class: "w-btn sm",
          type: "button",
          text: pg.collapsed ? "Expand sidebar" : "Collapse to rail",
          onClick: function () { pg.collapsed = !pg.collapsed; renderMainWindow(); renderFinderBar(); },
        }),
        el("button", {
          class: "w-btn sm" + (pg.holdingDrag ? " primary" : ""),
          type: "button",
          text: pg.holdingDrag ? "Showing D2 drop zones ✓" : "Hold drag state",
          onClick: function () { pg.holdingDrag = !pg.holdingDrag; renderMainWindow(); renderFinderBar(); },
        })
      )
    );
  }

  function renderScenarioBar() {
    var bar = document.getElementById("scenario-bar");
    if (!bar) return;
    bar.textContent = "";
    bar.appendChild(el("span", { class: "finder-lbl", text: "Try scenario:" }));

    var scenarios = [
      { label: "Host drop → ~/sheprd-inbox", fn: function () { runTransfer({ hostId: "gpu-runner", destDir: "~/sheprd-inbox", file: FINDER_FILES[0] }); } },
      { label: "Worktree drop → ~/code/sheprd", fn: function () { runTransfer({ hostId: "build-box", wsId: "bb-sheprd", destDir: "~/code/sheprd", file: FINDER_FILES[3] }); } },
      { label: "Folder stream (tar+zstd)", fn: function () { runTransfer({ hostId: "gpu-runner", wsId: "gr-exp14", destDir: "/data/runs/exp-14", file: FINDER_FILES[2] }); } },
      { label: "Name conflict (keep both)", fn: function () { runTransfer({ hostId: "build-box", destDir: "~/sheprd-inbox", file: FINDER_FILES[1], conflict: true }); } },
      { label: "SSH error + Retry", fn: function () { runTransfer({ hostId: "daytona-ml", destDir: "~/sheprd-inbox", file: FINDER_FILES[0], shouldFail: true }); } },
    ];
    scenarios.forEach(function (s) {
      bar.appendChild(el("button", { class: "w-btn sm", type: "button", text: s.label, onClick: s.fn }));
    });
  }

  // ─── Inline Job Controls Helper ──────────────────────────────────────────
  function appendInlineJobUI(rowEl, job, hostName) {
    rowEl.appendChild(el("div", {
      class: "sb-prog-bg" + (job.status === "done" ? " done" : job.status === "error" ? " err" : ""),
      style: "width:" + job.pct + "%",
    }));

    var tail = [];
    if (job.status === "running") {
      tail.push(el("span", { class: "sb-inline-stat", text: job.pct + "%" }));
      tail.push(el("button", {
        class: "sb-inline-btn",
        type: "button",
        title: "Cancel upload and remove .sheprd-part",
        text: "✕",
        onClick: function (ev) {
          ev.stopPropagation();
          if (job.timer) clearInterval(job.timer);
          delete pg.jobs[job.key];
          addLog("✕ Cancelled " + job.fileName + " on " + hostName + " — partial file removed", "err");
          renderAll();
        },
      }));
    } else if (job.status === "error") {
      tail.push(el("span", { class: "sb-inline-stat err", text: "Failed" }));
      tail.push(el("button", {
        class: "sb-inline-btn err",
        type: "button",
        text: "Retry",
        onClick: function (ev) {
          ev.stopPropagation();
          runTransfer({
            hostId: job.hostId,
            wsId: job.wsId,
            destDir: job.dest.slice(0, job.dest.lastIndexOf("/")),
            file: { name: job.origName, size: job.size, dir: job.dir, secret: job.secret },
            conflict: job.conflict,
            shouldFail: false,
          });
        },
      }));
    } else if (job.status === "done") {
      var copied = spec.final_details.clipboard === "auto_copy";
      tail.push(el("button", {
        class: "sb-inline-btn ok",
        type: "button",
        title: "Copy " + job.dest,
        text: copied ? "✓ Copied" : "✓ Copy path",
        onClick: function (ev) {
          ev.stopPropagation();
          notify("Copied " + hostName + ":" + job.dest);
        },
      }));
    }
    return tail;
  }

  // ─── D2 Drop-Zone Column (used both inline in sidebar and in rail popout) ─
  function buildD2DropColumn() {
    var col = el("div", { class: "drop-zones-col" });
    var cap = spec.final_details.pill_cap === "cap_3" ? 3 : 99;

    remoteHosts.forEach(function (h) {
      if (h.offline) {
        col.appendChild(
          el("div", { class: "dz-card offline", title: h.name + " is " + h.reason },
            el("div", { class: "dz-card-top" },
              el("span", { class: "dot gray" }),
              el("span", { class: "dz-name", text: h.name }),
              el("span", { class: "sb-host-tag", text: h.reason, style: "margin-left:auto;" })
            ),
            el("div", { class: "dz-path", text: "Resume host to drop files" })
          )
        );
        return;
      }

      var card = el("div", { class: "dz-card" });
      var visibleWs = h.workspaces.slice(0, cap);
      var hiddenCount = h.workspaces.length - visibleWs.length;

      var pills = el("div", { class: "dz-pills" });
      visibleWs.forEach(function (ws) {
        var pill = el("div", {
          class: "dz-ws-pill",
          title: "Drop straight into " + ws.path,
        },
          el("span", { text: "↳ " + ws.name }),
          el("span", { style: "color:var(--win-muted); font-size:10px;", text: ws.path })
        );
        pill.addEventListener("mouseenter", function () { card.classList.add("pill-focused"); });
        pill.addEventListener("mouseleave", function () { card.classList.remove("pill-focused"); });
        pill.addEventListener("dragover", function (ev) {
          ev.preventDefault();
          ev.stopPropagation();
          card.classList.remove("hovered");
          card.classList.add("pill-focused");
          pill.classList.add("hovered");
        });
        pill.addEventListener("dragleave", function () {
          pill.classList.remove("hovered");
          card.classList.remove("pill-focused");
        });
        pill.addEventListener("drop", function (ev) {
          ev.preventDefault();
          ev.stopPropagation();
          pill.classList.remove("hovered");
          card.classList.remove("pill-focused");
          runTransfer({ hostId: h.id, wsId: ws.id, destDir: ws.path, file: payloadFromEvent(ev) });
        });
        pill.addEventListener("click", function (ev) {
          ev.stopPropagation();
          runTransfer({ hostId: h.id, wsId: ws.id, destDir: ws.path, file: pg.activeFile });
        });
        pills.appendChild(pill);
      });
      if (hiddenCount > 0) {
        pills.appendChild(el("div", { class: "dz-more", text: "+" + hiddenCount + " more worktree" + (hiddenCount > 1 ? "s" : "") }));
      }

      card.appendChild(
        el("div", { class: "dz-card-top" },
          el("span", { class: "dot " + h.dot }),
          el("span", { class: "dz-name", text: h.name }),
          el("span", { class: "sb-host-tag", text: h.tag, style: "margin-left:auto;" })
        )
      );
      card.appendChild(
        el("div", { class: "dz-path" },
          el("span", { text: "→ ~/sheprd-inbox/" }),
          el("span", { class: "target-tag", text: "Drop here" })
        )
      );
      if (visibleWs.length) card.appendChild(pills);

      card.addEventListener("dragover", function (ev) {
        ev.preventDefault();
        ev.stopPropagation();
        card.classList.add("hovered");
      });
      card.addEventListener("dragleave", function () {
        card.classList.remove("hovered");
      });
      card.addEventListener("drop", function (ev) {
        ev.preventDefault();
        ev.stopPropagation();
        card.classList.remove("hovered");
        runTransfer({ hostId: h.id, destDir: "~/sheprd-inbox", file: payloadFromEvent(ev) });
      });
      card.addEventListener("click", function () {
        runTransfer({ hostId: h.id, destDir: "~/sheprd-inbox", file: pg.activeFile });
      });

      col.appendChild(card);
    });
    return col;
  }

  // ─── Resting Sidebar ─────────────────────────────────────────────────────
  function buildRestingSidebar() {
    if (pg.collapsed) {
      var rail = el("aside", { class: "win-sidebar collapsed" });
      var stack = el("div", { class: "rail-stack" });
      HOSTS.forEach(function (h) {
        stack.appendChild(
          el("div", { class: "rail-dot-btn", title: h.name }, h.short, el("span", { class: "dot " + h.dot }))
        );
      });
      rail.appendChild(stack);
      return rail;
    }

    var sb = el("aside", { class: "win-sidebar" });
    sb.appendChild(el("div", { class: "sb-head" }, el("span", { text: "Spaces" }), el("span", { text: "drag files here" })));

    var spaces = el("div", { class: "sb-spaces" });
    HOSTS.forEach(function (h) {
      var hostJob = pg.jobs["host:" + h.id];
      var grp = el("div", { class: "sb-host-group" });
      var hdr = el("div", { class: "sb-host-header" + (hostJob && hostJob.status === "error" ? " err" : "") });
      var tail = hostJob ? appendInlineJobUI(hdr, hostJob, h.name) : [el("span", { class: "sb-host-tag", text: h.offline ? h.reason : h.tag })];
      hdr.appendChild(el("span", { class: "dot " + h.dot }));
      hdr.appendChild(el("span", { class: "sb-host-title", text: h.name }));
      tail.forEach(function (t) { hdr.appendChild(t); });
      grp.appendChild(hdr);

      if (hostJob && hostJob.status === "done") {
        grp.appendChild(
          el("div", { class: "sb-inline-meta" },
            el("span", { text: "↳ " + hostJob.dest }),
            hostJob.conflict ? el("span", { text: "renamed" }) : null
          )
        );
      } else if (hostJob && hostJob.status === "error") {
        grp.appendChild(el("div", { class: "sb-inline-meta err", text: "✕ " + hostJob.speed + " · .sheprd-part removed" }));
      }

      h.workspaces.forEach(function (ws) {
        var wsJob = pg.jobs["ws:" + ws.id];
        var row = el("div", { class: "sb-ws" + (ws.active ? " active" : "") + (wsJob ? " has-job" : "") });
        var wsTail = wsJob ? appendInlineJobUI(row, wsJob, h.name) : [];
        row.appendChild(el("span", { class: "dot " + (ws.active ? "blue" : "gray") }));
        row.appendChild(el("span", { class: "sb-ws-name", text: ws.name }));
        wsTail.forEach(function (t) { row.appendChild(t); });
        grp.appendChild(row);
        if (wsJob && wsJob.status === "done") {
          grp.appendChild(el("div", { class: "sb-inline-meta", text: "↳ " + wsJob.dest }));
        }
      });
      spaces.appendChild(grp);
    });
    sb.appendChild(spaces);

    sb.appendChild(
      el("div", { class: "sb-agents" },
        el("div", { class: "sb-agents-lbl", text: "Agents" }),
        el("div", { class: "sb-agent-row" }, el("span", { class: "dot green" }), el("span", { text: "claude · sheprd" })),
        el("div", { class: "sb-agent-row" }, el("span", { class: "dot amber" }), el("span", { text: "codex · exp-14" }))
      )
    );
    sb.appendChild(el("div", { class: "sb-footer" }, el("span", { text: "All Devices" }), el("span", { text: "4 online · 1 paused" })));
    return sb;
  }

  // ─── Main Window Renderer ────────────────────────────────────────────────
  function renderMainWindow() {
    var root = document.getElementById("frame-main");
    if (!root) return;
    root.textContent = "";

    var dragging = pg.holdingDrag || pg.liveDrag;

    root.appendChild(
      el("div", { class: "win-titlebar" },
        el("div", { class: "traffic" }, el("i"), el("i"), el("i")),
        el("div", { class: "win-tabs" },
          el("span", { class: "wtab active", text: "editor · render.rs" }),
          el("span", { class: "wtab", text: "claude · release" }),
          el("span", { class: "wtab", text: "+" })
        ),
        el("div", { class: "win-title-right" },
          el("span", { class: "win-host-pill" }, el("span", { class: "dot green" }), "Local")
        )
      )
    );

    var main = el("div", { class: "win-main" });

    var sb;
    if (dragging && !pg.collapsed) {
      sb = el("aside", { class: "win-sidebar" },
        el("div", { class: "drop-banner" },
          el("span", { text: "Drop onto host or worktree" }),
          el("span", { text: pg.activeFile.name })
        ),
        buildD2DropColumn()
      );
    } else {
      sb = buildRestingSidebar();
    }

    sb.addEventListener("dragenter", function (ev) {
      ev.preventDefault();
      if (!pg.liveDrag && !pg.holdingDrag) {
        pg.liveDrag = true;
        renderMainWindow();
      }
    });
    sb.addEventListener("dragover", function (ev) { ev.preventDefault(); });
    main.appendChild(sb);

    // If sidebar is collapsed to rail and user drags over it, pop out the D2 drop column beside the rail
    if (dragging && pg.collapsed) {
      main.appendChild(
        el("div", { class: "rail-popout" },
          el("div", { class: "drop-banner" },
            el("span", { text: "Drop onto host or worktree" }),
            el("span", { text: pg.activeFile.name })
          ),
          buildD2DropColumn()
        )
      );
    }

    // Terminal area showing live transfer log
    var term = el("div", { class: "term-area" + (dragging ? " term-dimmed" : "") },
      el("div", {}, el("span", { class: "t-prompt", text: "local ~/code/sheprd" }), " ", el("span", { class: "t-cmd", text: "git status -sb" })),
      el("div", { class: "t-dim", text: "## main...origin/main" }),
      el("div", { style: "margin-top:6px;", class: "t-dim", text: "# Drop onto terminal → existing paste / /tmp upload" }),
      el("div", { class: "t-dim", text: "# Drop onto Spaces sidebar → D2 host & worktree drop zones" })
    );
    var logBox = el("div", { class: "t-log" });
    pg.logs.forEach(function (l) {
      logBox.appendChild(el("div", { class: "t-log-line " + l.cls, text: l.text }));
    });
    term.appendChild(logBox);
    main.appendChild(term);

    root.appendChild(main);

    root.appendChild(
      el("div", { class: "win-statusbar" },
        el("span", { text: dragging ? "Local hidden · Drop on host (~/sheprd-inbox/) or worktree pill · Esc to cancel" : "Local · 4 online · 1 paused" }),
        el("span", { text: "Conflict: keep_both · Folders: tar+zstd" })
      )
    );
  }

  // ─── Section 02: Edge-Case Static Visual Specs ───────────────────────────
  function renderEdgeCases() {
    var grid = document.getElementById("edge-grid");
    if (!grid) return;
    grid.textContent = "";

    // 1. 5+ worktrees cap
    grid.appendChild(
      el("article", { class: "edge-card" },
        el("h3", { text: "1. Host with many worktrees" }),
        el("p", { text: "Caps visible pills at 3 (or scrolls) so every other remote host stays reachable without scrolling during a drag." }),
        el("div", { class: "edge-mock" },
          el("div", { class: "dz-card", style: "pointer-events:none;" },
            el("div", { class: "dz-card-top" }, el("span", { class: "dot green" }), el("span", { class: "dz-name", text: "build-box" }), el("span", { class: "sb-host-tag", text: "SSH", style: "margin-left:auto;" })),
            el("div", { class: "dz-path", text: "→ ~/sheprd-inbox/" }),
            el("div", { class: "dz-pills" },
              el("div", { class: "dz-ws-pill" }, el("span", { text: "↳ sheprd · release" })),
              el("div", { class: "dz-ws-pill" }, el("span", { text: "↳ herdr-core" })),
              el("div", { class: "dz-ws-pill" }, el("span", { text: "↳ relay-bench" })),
              el("div", { class: "dz-more", text: "+2 more worktrees" })
            )
          )
        )
      )
    );

    // 2. Offline / paused host
    grid.appendChild(
      el("article", { class: "edge-card" },
        el("h3", { text: "2. Paused or offline host" }),
        el("p", { text: "Remains visible so the layout doesn't jump, but dimmed and non-droppable with a clear status label." }),
        el("div", { class: "edge-mock" },
          el("div", { class: "dz-card offline", style: "pointer-events:none;" },
            el("div", { class: "dz-card-top" }, el("span", { class: "dot gray" }), el("span", { class: "dz-name", text: "staging-eu" }), el("span", { class: "sb-host-tag", text: "Paused", style: "margin-left:auto;" })),
            el("div", { class: "dz-path", text: "Resume host to drop files" })
          ),
          el("div", { class: "dz-card offline", style: "pointer-events:none;" },
            el("div", { class: "dz-card-top" }, el("span", { class: "dot red" }), el("span", { class: "dz-name", text: "old-vm" }), el("span", { class: "sb-host-tag", text: "Offline", style: "margin-left:auto;" })),
            el("div", { class: "dz-path", text: "SSH unreachable" })
          )
        )
      )
    );

    // 3. Keep both auto-rename
    grid.appendChild(
      el("article", { class: "edge-card" },
        el("h3", { text: "3. Name collision (keep both)" }),
        el("p", { text: "Zero prompt: writes atomically to config (2).toml and shows the exact saved name beneath the host row." }),
        el("div", { class: "edge-mock" },
          el("div", { class: "sb-host-header" },
            el("div", { class: "sb-prog-bg done", style: "width:100%" }),
            el("span", { class: "dot green" }),
            el("span", { class: "sb-host-title", text: "build-box" }),
            el("span", { class: "sb-inline-btn ok", text: "✓ Copy path" })
          ),
          el("div", { class: "sb-inline-meta" }, el("span", { text: "↳ ~/sheprd-inbox/config (2).toml" }), el("span", { text: "renamed" }))
        )
      )
    );

    // 4. Cancel & Error Retry inline
    grid.appendChild(
      el("article", { class: "edge-card" },
        el("h3", { text: "4. Inline cancel & failure retry" }),
        el("p", { text: "Cancel kills only the upload SSH command and cleans .sheprd-part; failures stay inline with a one-click Retry." }),
        el("div", { class: "edge-mock" },
          el("div", { class: "sb-host-header" },
            el("div", { class: "sb-prog-bg", style: "width:64%" }),
            el("span", { class: "dot green" }),
            el("span", { class: "sb-host-title", text: "gpu-runner" }),
            el("span", { class: "sb-inline-stat", text: "64%" }),
            el("span", { class: "sb-inline-btn", text: "✕" })
          ),
          el("div", { class: "sb-host-header err" },
            el("div", { class: "sb-prog-bg err", style: "width:56%" }),
            el("span", { class: "dot amber" }),
            el("span", { class: "sb-host-title", text: "daytona-ml" }),
            el("span", { class: "sb-inline-stat err", text: "Failed" }),
            el("span", { class: "sb-inline-btn err", text: "Retry" })
          )
        )
      )
    );
  }

  // ─── Summary & Controls ──────────────────────────────────────────────────
  function updateSummary() {
    var sum = document.getElementById("picks-summary");
    if (!sum) return;
    sum.textContent = "";
    var parts = [
      ["Design", "D2 + Inline progress"],
      ["Worktree drop progress", spec.final_details.progress_row],
      ["Clipboard", spec.final_details.clipboard],
      ["Worktree pills", spec.final_details.pill_cap],
    ];
    parts.forEach(function (p, i) {
      if (i > 0) sum.appendChild(document.createTextNode(" · "));
      sum.appendChild(document.createTextNode(p[0] + ": "));
      sum.appendChild(el("strong", { text: p[1] }));
    });
  }

  function renderAll() {
    renderFinderBar();
    renderScenarioBar();
    renderMainWindow();
    renderEdgeCases();
    updateSummary();
  }

  document.querySelectorAll(".dec-card").forEach(function (card) {
    var key = card.getAttribute("data-decision");
    card.querySelectorAll(".dec-choices button").forEach(function (btn) {
      btn.addEventListener("click", function () {
        spec.final_details[key] = btn.getAttribute("data-val");
        card.querySelectorAll(".dec-choices button").forEach(function (b) { b.classList.toggle("selected", b === btn); });
        renderMainWindow();
        updateSummary();
      });
    });
  });

  var themeBtn = document.getElementById("theme-toggle");
  if (themeBtn) {
    themeBtn.addEventListener("click", function () {
      var root = document.documentElement;
      var cur = root.getAttribute("data-theme");
      var prefersDark = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches;
      root.setAttribute("data-theme", cur ? (cur === "dark" ? "light" : "dark") : (prefersDark ? "light" : "dark"));
    });
  }

  var resetBtn = document.getElementById("reset-demo");
  if (resetBtn) {
    resetBtn.addEventListener("click", function () {
      Object.keys(pg.jobs).forEach(function (k) {
        if (pg.jobs[k] && pg.jobs[k].timer) clearInterval(pg.jobs[k].timer);
      });
      pg.jobs = {};
      pg.holdingDrag = true;
      pg.liveDrag = false;
      pg.collapsed = false;
      pg.logs = [{ cls: "", text: "# Reset. Drag a file onto the Spaces sidebar or click a scenario above." }];
      renderAll();
      notify("Demo reset");
    });
  }

  var sendBtn = document.getElementById("send-picks");
  if (sendBtn) {
    sendBtn.addEventListener("click", function () {
      var summary =
        "Approved D2 host drop-zone spec — Worktree progress: " + spec.final_details.progress_row +
        ", Clipboard: " + spec.final_details.clipboard +
        ", Pill cap: " + spec.final_details.pill_cap;
      if (window.HerdrKit && window.HerdrKit.send) {
        window.HerdrKit.send(summary, spec);
      } else if (window.herdr && window.herdr.send) {
        window.herdr.send(summary, spec);
      } else {
        alert(summary + "\n" + JSON.stringify(spec, null, 2));
      }
    });
  }

  renderAll();
})();
