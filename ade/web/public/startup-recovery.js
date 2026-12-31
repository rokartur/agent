const details = document.querySelector("section");
const message = document.querySelector('[role="status"]');
document.querySelector("button").addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(details.innerText);
    message.textContent = "Details copied.";
  } catch {
    const range = document.createRange();
    range.selectNodeContents(details);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    message.textContent = "Details selected. Use the Copy shortcut.";
  }
});
