// Picks the download for the visitor's system. Without JavaScript the button stays a link to the
// releases page. Release assets are named inflexible-<version>-<target>.tar.gz (.zip on Windows),
// so the name changes with every version: the script reads the latest release from the GitHub API
// instead of guessing the URL, and falls back to the releases page when that fails.
(function () {
  "use strict";

  var RELEASES = "https://github.com/gustavodomenico/inflexible/releases";
  var API = "https://api.github.com/repos/gustavodomenico/inflexible/releases/latest";

  var PLATFORMS = {
    "macos-arm64": { label: "macOS (Apple Silicon)", target: "aarch64-apple-darwin" },
    "macos-x64": { label: "macOS (Intel)", target: "x86_64-apple-darwin" },
    "linux-x64": { label: "Linux (x64)", target: "x86_64-unknown-linux-gnu" },
    "linux-arm64": { label: "Linux (arm64)", target: "aarch64-unknown-linux-gnu" },
    "windows-x64": { label: "Windows (x64)", target: "x86_64-pc-windows-msvc" },
  };

  var button = document.getElementById("download-button");
  var status = document.getElementById("download-status");
  var list = document.getElementById("platform-list");
  if (!button || !status || !list) {
    return;
  }

  /** The platform key of the visitor's system, or null when there is no build for it. */
  function detect() {
    var ua = navigator.userAgent || "";
    var data = navigator.userAgentData;
    var platform = ((data && data.platform) || navigator.platform || "").toLowerCase();
    var lower = ua.toLowerCase();
    if (/android|iphone|ipad|ipod|cros/.test(lower)) {
      return Promise.resolve(null);
    }
    var arm = /arm|aarch64/.test(lower);
    if (/mac/.test(platform) || /macintosh|mac os x/.test(lower)) {
      // Browsers hide the architecture of a Mac (Safari and Firefox always say Intel). Chromium
      // can tell; otherwise assume Apple Silicon, which is every Mac sold since 2020.
      if (data && data.getHighEntropyValues) {
        return data.getHighEntropyValues(["architecture"]).then(
          function (values) {
            return values.architecture === "x86" ? "macos-x64" : "macos-arm64";
          },
          function () {
            return "macos-arm64";
          },
        );
      }
      return Promise.resolve("macos-arm64");
    }
    if (/win/.test(platform) || /windows/.test(lower)) {
      return Promise.resolve("windows-x64");
    }
    if (/linux|x11/.test(platform + " " + lower)) {
      return Promise.resolve(arm || /aarch64|armv8/.test(platform) ? "linux-arm64" : "linux-x64");
    }
    return Promise.resolve(null);
  }

  function assetFor(release, key) {
    var target = PLATFORMS[key].target;
    var assets = release.assets || [];
    for (var i = 0; i < assets.length; i++) {
      var name = assets[i].name || "";
      if (name.indexOf("-" + target + ".") !== -1 && /\.(tar\.gz|zip)$/.test(name)) {
        return assets[i];
      }
    }
    return null;
  }

  function addLink(label, href) {
    var item = document.createElement("li");
    var link = document.createElement("a");
    link.href = href;
    link.textContent = label;
    item.appendChild(link);
    list.appendChild(item);
  }

  function showReleases(message) {
    status.textContent = message + " ";
    var link = document.createElement("a");
    link.href = RELEASES;
    link.textContent = "All releases";
    status.appendChild(link);
    status.appendChild(document.createTextNode("."));
  }

  fetch(API, { headers: { Accept: "application/vnd.github+json" } })
    .then(function (response) {
      if (response.status === 404) {
        return null;
      }
      if (!response.ok) {
        throw new Error("GitHub answered " + response.status);
      }
      return response.json();
    })
    .then(function (release) {
      if (!release) {
        showReleases("There is no release yet. Build from source with cargo (below).");
        return null;
      }
      list.textContent = "";
      Object.keys(PLATFORMS).forEach(function (key) {
        var asset = assetFor(release, key);
        if (asset) {
          addLink(PLATFORMS[key].label, asset.browser_download_url);
        }
      });
      addLink("All files, with SHA256SUMS", release.html_url || RELEASES);
      return detect().then(function (key) {
        var asset = key && assetFor(release, key);
        if (!asset) {
          showReleases("No download matches your system; pick one under other platforms.");
          return;
        }
        button.href = asset.browser_download_url;
        button.textContent = "Download for " + PLATFORMS[key].label;
        status.textContent =
          (release.name || release.tag_name) + ", experimental. " +
          (key === "macos-arm64" ? "On an Intel Mac, pick the Intel build under other platforms." : "");
      });
    })
    .catch(function () {
      showReleases("Could not read the latest release.");
    });
})();
