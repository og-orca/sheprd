(() => {
  const themeBtn = document.getElementById("theme-toggle");
  const root = document.documentElement;
  themeBtn.addEventListener("click", () => {
    const next = root.getAttribute("data-theme") === "light" ? "dark" : "light";
    root.setAttribute("data-theme", next);
  });

  // ── Flow 1: Sync Spaces Across Hosts (+ Include linked worktrees) ────
  const allState = { stage: "ready", includeWorktrees: true };
  const allSeg = document.getElementById("all-stage-seg");
  const allWtToggle = document.getElementById("all-wt-toggle");
  const allModal = document.getElementById("all-modal");
  const allScrim = document.getElementById("all-scrim");
  const allFlash = document.getElementById("all-flash");
  const allSidebar = document.getElementById("all-laptop-synced");

  function renderAll() {
    for (const b of allSeg.querySelectorAll("button")) {
      b.classList.toggle("is-active", b.dataset.stage === allState.stage);
    }
    allWtToggle.checked = allState.includeWorktrees;
    allScrim.classList.toggle("hidden", allState.stage === "done");
    allFlash.hidden = allState.stage !== "done";

    if (allState.stage === "done") {
      const wtRows = allState.includeWorktrees
        ? `<div class="space-row child is-new"><span class="sp-icon">↳</span><span>fix-oauth-refresh</span><span class="pr-badge">#418</span></div>
           <div class="space-row child is-new"><span class="sp-icon">↳</span><span>feat-jmap-push</span><span class="pr-badge">#421</span></div>
           <div class="space-row child is-new"><span class="sp-icon">↳</span><span>perf-search-index</span><span class="pr-badge">#424</span></div>
           <div class="space-row child is-new"><span class="sp-icon">↳</span><span>wip-local-draft</span><span class="unpushed-tag">local</span></div>`
        : "";
      allSidebar.innerHTML =
        `<div class="space-row is-new"><span class="sp-icon">⎇</span><span>moonmail</span><span class="branch">main</span></div>` +
        wtRows;
      allFlash.textContent = allState.includeWorktrees
        ? "✓ Synced 6 spaces across hosts (1 open, 2 clones, 4 worktrees)."
        : "✓ Synced 2 spaces across hosts.";
      return;
    }

    allSidebar.innerHTML = "";
    if (allState.stage === "scanning") {
      allModal.innerHTML = `
        <div class="modal-title">Checking spaces across 2 hosts…</div>
        <div class="progress-track"><div class="progress-fill busy"></div></div>
        <div class="modal-sub">Comparing open folders, Git repositories${allState.includeWorktrees ? ", and linked worktrees" : ""} across connected hosts.</div>
        <div class="modal-actions"><button class="btn" data-all-stage="ready">Cancel</button></div>`;
    } else if (allState.stage === "ready") {
      const wtOps = allState.includeWorktrees
        ? `<div class="op-row"><span class="op-name">MacBook Pro · moonmail / fix-oauth-refresh</span><span class="badge worktree">Worktree</span></div>
           <div class="op-row"><span class="op-name">MacBook Pro · moonmail / feat-jmap-push <span class="dirty-dot">●</span></span><span class="badge worktree">Worktree</span></div>
           <div class="op-row"><span class="op-name">MacBook Pro · moonmail / perf-search-index</span><span class="badge worktree">Worktree</span></div>
           <div class="op-row"><span class="op-name">MacBook Pro · moonmail / wip-local-draft</span><span class="badge worktree">Worktree</span></div>`
        : "";
      const summary = allState.includeWorktrees
        ? "Clone 2 missing repositories and create 4 linked worktrees across 2 connected hosts."
        : "Clone 2 missing repositories across 2 connected hosts.";
      const dirtyNote = allState.includeWorktrees
        ? `<div class="note-line warn">1 worktree on studio has uncommitted changes; only its committed branch is synced.</div>`
        : `<div class="note-line">Linked worktrees are skipped.</div>`;
      allModal.innerHTML = `
        <div class="modal-title">Sync spaces across hosts</div>
        <label class="modal-check"><input type="checkbox" id="modal-wt-check" ${allState.includeWorktrees ? "checked" : ""}><span>Include linked worktrees</span></label>
        <div class="modal-sub">${summary}</div>
        <div class="op-list">
          <div class="op-row"><span class="op-name">MacBook Pro · moonmail</span><span class="badge clone">Clone</span></div>
          ${wtOps}
          <div class="op-row"><span class="op-name">studio · herdr-gpui</span><span class="badge clone">Clone</span></div>
        </div>
        <div class="note-line">1 folder will be skipped (missing non-Git folder: notes on MacBook Pro).</div>
        ${dirtyNote}
        <div class="modal-actions">
          <button class="btn" data-all-stage="scanning">Rescan</button>
          <button class="btn primary" data-all-stage="running">Sync</button>
        </div>`;
      document.getElementById("modal-wt-check").addEventListener("change", (e) => {
        allState.includeWorktrees = e.target.checked;
        renderAll();
      });
    } else if (allState.stage === "running") {
      const total = allState.includeWorktrees ? 6 : 2;
      const done = allState.includeWorktrees ? 4 : 1;
      allModal.innerHTML = `
        <div class="modal-title">Syncing spaces (${done} of ${total})</div>
        <div class="progress-track"><div class="progress-fill" style="width:${Math.round((done / total) * 100)}%"></div></div>
        <div class="modal-sub">${allState.includeWorktrees ? "Creating worktree perf-search-index on MacBook Pro…" : "Cloning moonmail on MacBook Pro…"}</div>
        <div class="note-line">Hiding this dialog leaves the sync running in the background.</div>
        <div class="modal-actions">
          <button class="btn danger" data-all-stage="ready">Stop</button>
          <button class="btn primary" data-all-stage="done">Hide</button>
        </div>`;
    }

    for (const btn of allModal.querySelectorAll("[data-all-stage]")) {
      btn.addEventListener("click", () => {
        allState.stage = btn.dataset.allStage;
        renderAll();
      });
    }
  }

  allSeg.addEventListener("click", (e) => {
    if (e.target.dataset.stage) {
      allState.stage = e.target.dataset.stage;
      renderAll();
    }
  });
  allWtToggle.addEventListener("change", () => {
    allState.includeWorktrees = allWtToggle.checked;
    renderAll();
  });

  // ── Flow 2: Per-project Sync project & worktrees to… ─────────────────
  const projState = { stage: "menu", targetHost: "MacBook Pro" };
  const projSeg = document.getElementById("proj-stage-seg");
  const projModal = document.getElementById("proj-modal");
  const projScrim = document.getElementById("proj-scrim");
  const projFlash = document.getElementById("proj-flash");
  const projSidebar = document.getElementById("proj-laptop-synced");

  function renderProj() {
    for (const b of projSeg.querySelectorAll("button")) {
      b.classList.toggle("is-active", b.dataset.stage === projState.stage);
    }
    projScrim.classList.toggle("hidden", projState.stage === "done");
    projFlash.hidden = projState.stage !== "done";
    projModal.classList.toggle("popover", projState.stage === "menu");

    if (projState.stage === "done") {
      projSidebar.innerHTML = `
        <div class="space-row is-new"><span class="sp-icon">⎇</span><span>moonmail</span><span class="branch">main</span></div>
        <div class="space-row child is-new"><span class="sp-icon">↳</span><span>fix-oauth-refresh</span><span class="pr-badge">#418</span></div>
        <div class="space-row child is-new"><span class="sp-icon">↳</span><span>feat-jmap-push</span><span class="pr-badge">#421</span></div>
        <div class="space-row child is-new"><span class="sp-icon">↳</span><span>perf-search-index</span><span class="pr-badge">#424</span></div>
        <div class="space-row child is-new"><span class="sp-icon">↳</span><span>wip-local-draft</span><span class="unpushed-tag">local</span></div>`;
      projFlash.textContent = `✓ Synced moonmail and 4 worktrees to ${projState.targetHost}.`;
      return;
    }

    projSidebar.innerHTML = "";
    if (projState.stage === "menu") {
      projModal.innerHTML = `
        <div class="modal-title"><span>moonmail <span class="op-sub">· main</span></span><span class="badge">studio</span></div>
        <div class="tile-grid">
          <div class="tile">New worktree</div>
          <div class="tile">Fan out</div>
          <div class="tile">Rename</div>
          <div class="tile muted">Teleport</div>
          <div class="tile muted">Teleport back</div>
          <div class="tile">Close group</div>
        </div>
        <div class="pop-rows">
          <div class="pop-row">Issues and pull requests</div>
          <div class="pop-row">Open worktree…</div>
          <div class="pop-row highlight" data-proj-stage="choose">↻ Sync project &amp; worktrees to…</div>
          <div class="pop-row">Collapse group</div>
        </div>`;
    } else if (projState.stage === "choose") {
      projModal.innerHTML = `
        <div class="modal-title">Sync moonmail to another host</div>
        <div class="modal-sub">Choose which connected host should receive <b>moonmail</b> and its 4 open linked worktrees from <b>studio</b>.</div>
        <div class="host-pick">
          <div class="host-option ${projState.targetHost === "MacBook Pro" ? "selected" : ""}" data-pick="MacBook Pro">
            <span><b>MacBook Pro</b> <span class="op-sub">· This computer</span></span>
            <span class="dot online"></span>
          </div>
          <div class="host-option ${projState.targetHost === "linux-box" ? "selected" : ""}" data-pick="linux-box">
            <span><b>linux-box</b> <span class="op-sub">· SSH (fleet)</span></span>
            <span class="dot online"></span>
          </div>
        </div>
        <div class="modal-actions">
          <button class="btn" data-proj-stage="menu">Back</button>
          <button class="btn primary" data-proj-stage="ready">Continue</button>
        </div>`;
      for (const opt of projModal.querySelectorAll("[data-pick]")) {
        opt.addEventListener("click", () => {
          projState.targetHost = opt.dataset.pick;
          renderProj();
        });
      }
    } else if (projState.stage === "ready") {
      projModal.innerHTML = `
        <div class="modal-title">Sync moonmail → ${projState.targetHost}</div>
        <div class="modal-sub">Clone 1 repository and create 4 linked worktrees on <b>${projState.targetHost}</b>.</div>
        <div class="op-list">
          <div class="op-row"><span class="op-name">moonmail <span class="op-sub">~/code/moonmail</span></span><span class="badge clone">Clone</span></div>
          <div class="op-row"><span class="op-name">fix-oauth-refresh <span class="pr-badge">#418</span></span><span class="badge worktree">Worktree</span></div>
          <div class="op-row"><span class="op-name">feat-jmap-push <span class="pr-badge">#421</span> <span class="dirty-dot">●</span></span><span class="badge worktree">Worktree</span></div>
          <div class="op-row"><span class="op-name">perf-search-index <span class="pr-badge">#424</span></span><span class="badge worktree">Worktree</span></div>
          <div class="op-row"><span class="op-name">wip-local-draft <span class="unpushed-tag">bundle</span></span><span class="badge worktree">Worktree</span></div>
        </div>
        <div class="note-line warn">1 worktree on studio has uncommitted changes; only its committed branch is synced.</div>
        <div class="note-line">Existing workspaces on studio and ${projState.targetHost} are kept untouched.</div>
        <div class="modal-actions">
          <button class="btn" data-proj-stage="choose">Cancel</button>
          <button class="btn primary" data-proj-stage="running">Sync</button>
        </div>`;
    } else if (projState.stage === "running") {
      projModal.innerHTML = `
        <div class="modal-title">Syncing moonmail (3 of 5)</div>
        <div class="progress-track"><div class="progress-fill" style="width:60%"></div></div>
        <div class="modal-sub">Creating worktree feat-jmap-push on ${projState.targetHost}…</div>
        <div class="note-line">Hiding this dialog leaves the sync running in the background.</div>
        <div class="modal-actions">
          <button class="btn danger" data-proj-stage="ready">Stop</button>
          <button class="btn primary" data-proj-stage="done">Hide</button>
        </div>`;
    }

    for (const btn of projModal.querySelectorAll("[data-proj-stage]")) {
      btn.addEventListener("click", () => {
        projState.stage = btn.dataset.projStage;
        renderProj();
      });
    }
  }

  projSeg.addEventListener("click", (e) => {
    if (e.target.dataset.stage) {
      projState.stage = e.target.dataset.stage;
      renderProj();
    }
  });

  renderAll();
  renderProj();
})();
