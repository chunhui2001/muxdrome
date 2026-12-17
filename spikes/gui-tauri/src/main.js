const { invoke } = window.__TAURI__.core;

window.addEventListener("DOMContentLoaded", () => {
  const statusEl = document.querySelector("#status");
  const runBtn = document.querySelector("#run");

  runBtn.addEventListener("click", async () => {
    runBtn.disabled = true;
    statusEl.textContent = "running async sleep (1s)…";
    try {
      const elapsedMs = await invoke("run_async_task");
      statusEl.textContent = `done in ${elapsedMs} ms (tauri async command)`;
    } catch (err) {
      statusEl.textContent = `error: ${err}`;
    } finally {
      runBtn.disabled = false;
    }
  });
});
