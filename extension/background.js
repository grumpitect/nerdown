// Sends Chrome downloads to the nerdload app. The app is started if it is closed.
// Chrome's own download is cancelled only after the app has accepted the link,
// so if nerdload is missing or refuses, Chrome simply downloads the file itself.

const HOST = "dev.nerdload.host";

async function enabled() {
  const { on } = await chrome.storage.local.get("on");
  return on !== false;
}

async function badge() {
  const on = await enabled();
  await chrome.action.setBadgeText({ text: on ? "" : "off" });
  await chrome.action.setBadgeBackgroundColor({ color: "#888888" });
}

function sendToApp(url, referrer, cookies) {
  return new Promise((resolve) => {
    chrome.runtime.sendNativeMessage(
      HOST,
      { url, referrer: referrer || null, cookies: cookies || null, user_agent: navigator.userAgent },
      (reply) => resolve(!chrome.runtime.lastError && !!reply && reply.ok === true),
    );
  });
}

async function cookieHeader(url) {
  try {
    const list = await chrome.cookies.getAll({ url });
    return list.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch (_) {
    return "";
  }
}

chrome.downloads.onCreated.addListener(async (item) => {
  if (!(await enabled())) return;
  const url = item.finalUrl || item.url;
  // Only plain web links can be fetched by the app. Not blob:, data: or file:.
  if (!/^https?:\/\//i.test(url) || item.byExtensionId) return;
  if (item.state !== "in_progress") return;
  const ok = await sendToApp(url, item.referrer, await cookieHeader(url));
  if (ok) {
    chrome.downloads.cancel(item.id, () => {
      void chrome.runtime.lastError;
      chrome.downloads.erase({ id: item.id });
    });
  }
});

chrome.action.onClicked.addListener(async () => {
  await chrome.storage.local.set({ on: !(await enabled()) });
  await badge();
});

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: "nerdload-link", title: "Download with nerdload", contexts: ["link"] });
  badge();
});
chrome.runtime.onStartup.addListener(badge);

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId !== "nerdload-link" || !info.linkUrl) return;
  await sendToApp(info.linkUrl, tab && tab.url, await cookieHeader(info.linkUrl));
});
