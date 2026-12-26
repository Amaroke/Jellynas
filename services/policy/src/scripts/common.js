(() => {
  const text = (tag, content, className) => {
    const element = document.createElement(tag);
    element.textContent = content;
    if (className) element.className = className;
    return element;
  };
  const headers = () => ({
    Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"`,
    "Content-Type": "application/json",
  });
  const itemId = () =>
    new URLSearchParams(location.hash.split("?")[1] || "").get("id");
  const dialog = (prefix, title, note) => {
    const whole = text("div", "", `${prefix}Dialog`);
    const box = text("div", "", `${prefix}Box`);
    const list = text("div", "", `${prefix}List`);
    const close = () => whole.remove();
    const button = text("button", "Fermer", "emby-button raised button-submit");
    button.type = "button";
    button.addEventListener("click", close);
    box.append(
      text("h2", title),
      list,
      text("p", note, `${prefix}Note`),
      button,
    );
    whole.append(box);
    whole.addEventListener("click", (event) => {
      if (event.target === whole) close();
    });
    document.body.append(whole);
    return { list, close };
  };
  const menuEntry = (className, icon, label, open) => {
    const home = document.querySelector(".lnkHomePreferences");
    if (!home || home.parentElement.querySelector(`.${className}`)) return;
    const link = home.cloneNode(true);
    link.classList.replace("lnkHomePreferences", className);
    link.removeAttribute("href");
    link.style.cursor = "pointer";
    link.querySelector(".listItemIcon").className =
      `material-icons listItemIcon listItemIcon-transparent ${icon}`;
    link.querySelector(".listItemBodyText").textContent = label;
    link.addEventListener("click", (event) => {
      event.preventDefault();
      open();
    });
    home.after(link);
  };
  window.jellynas = { text, headers, itemId, dialog, menuEntry };
})();
