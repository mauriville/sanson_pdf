const platform = navigator.userAgentData?.platform || navigator.platform;
const downloadId = /^win/i.test(platform) ? "windows-download"
  : /^mac/i.test(platform) && navigator.maxTouchPoints < 2 ? "mac-download"
  : null;

if (downloadId) {
  document.getElementById(downloadId).classList.add("recommended");
}
