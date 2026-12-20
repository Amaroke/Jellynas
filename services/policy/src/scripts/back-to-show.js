new MutationObserver(() => {
  for (const page of document.querySelectorAll("#itemDetailPage:not(.hide)")) {
    const buttons = page.querySelector(".mainDetailButtons");
    const model = buttons && buttons.querySelector(".btnShuffle");
    if (!model) continue;
    let back = buttons.querySelector(".btnBackToShow");
    if (!back) {
      back = model.cloneNode(true);
      back.classList.replace("btnShuffle", "btnBackToShow");
      back.title = "Retour à la série";
      const content = back.querySelector(".detailButton-content");
      content.querySelector(".material-icons").className =
        "material-icons detailButton-icon arrow_back";
      const label = document.createElement("span");
      label.className = "backToShowLabel";
      label.textContent = "Retour à la série";
      content.append(label);
      back.addEventListener("click", () => {
        const show = page.querySelector(".nameContainer a[data-type='Series']");
        if (show)
          location.hash = `#/details?id=${show.dataset.id}&serverId=${show.dataset.serverid}`;
      });
      buttons.prepend(back);
    }
    back.classList.toggle(
      "hide",
      !page.querySelector(".nameContainer a[data-type='Series']"),
    );
  }
}).observe(document.body, { childList: true, subtree: true });
