(() => {
  const address = "/sagas/";
  const go = (event) => {
    event.preventDefault();
    event.stopPropagation();
    location.href = address;
  };
  const label = (button) => {
    const ripple = button.querySelector(".MuiTouchRipple-root");
    const inner = button.querySelector(".emby-button-foreground");
    if (inner) inner.textContent = "Sagas";
    else
      button.replaceChildren(
        document.createTextNode("Sagas"),
        ...(ripple ? [ripple] : []),
      );
  };
  const tab = () => {
    const home = /^#\/home(\?|$)/.test(location.hash) || location.hash === "";
    for (const placed of document.querySelectorAll(".sagasTab"))
      if (!home || !placed.isConnected) placed.remove();
    if (!home) return;
    const rows = [
      ...document.querySelectorAll(".headerTabs .emby-tabs-slider"),
      ...document.querySelectorAll('[role="tablist"]'),
    ];
    for (const row of rows) {
      if (row.querySelector(".sagasTab")) continue;
      const tabs = row.querySelectorAll('.emby-tab-button, [role="tab"]');
      const model = tabs[tabs.length - 1];
      if (!model || tabs.length > 3) continue;
      const button = model.cloneNode(true);
      button.classList.add("sagasTab");
      button.classList.remove("emby-tab-button-active", "Mui-selected");
      button.removeAttribute("data-index");
      button.setAttribute("aria-selected", "false");
      button.setAttribute("tabindex", "-1");
      if (button.hasAttribute("href")) button.setAttribute("href", address);
      label(button);
      button.addEventListener("click", go, true);
      model.after(button);
    }
  };
  const watch = () => tab();
  new MutationObserver(watch).observe(document.body, {
    childList: true,
    subtree: true,
  });
  window.addEventListener("hashchange", watch);
  watch();
})();
