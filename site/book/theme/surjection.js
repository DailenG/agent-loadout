// Docs website behavior on top of mdBook (see site/book/book.toml).
// - Screenshots written as <picture> with a prefers-color-scheme: dark
//   <source> follow the docs theme picked in the menu, not only the system's.
// - Clips (video.lo-clip, made by site/tools/docs-preprocess.mjs) play muted
//   while in view, unless the reader prefers reduced motion: then they show
//   the poster and the play button and never start on their own, and a clip
//   this script started pauses when the preference turns on. A clip the
//   reader played or paused is left to them.
// - The theme menu names navy "Dark", and a link leads back to the website.
(() => {
  "use strict";
  const html = document.documentElement;
  const DARK = ["navy", "coal", "ayu"];

  function syncPictures() {
    const dark = DARK.some((theme) => html.classList.contains(theme));
    for (const source of document.querySelectorAll("picture > source[data-lo-media], picture > source[media*='prefers-color-scheme']")) {
      if (!source.dataset.loMedia) source.dataset.loMedia = source.media;
      const forDark = /prefers-color-scheme:\s*dark/.test(source.dataset.loMedia);
      source.media = forDark === dark ? "all" : "not all";
    }
  }
  syncPictures();
  new MutationObserver(syncPictures).observe(html, { attributes: true, attributeFilter: ["class"] });

  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const clips = document.querySelectorAll("video.lo-clip");
  if (clips.length && "IntersectionObserver" in window) {
    const ours = new WeakSet();
    const readerControlled = new WeakSet();
    const inView = new Set();
    const run = (video, action) => {
      ours.add(video);
      if (action === "pause") video.pause();
      // A refused autoplay fires no play event and leaves the poster and controls.
      else video.play().catch(() => ours.delete(video));
    };
    const seen = new IntersectionObserver((entries) => {
      for (const { target, isIntersecting } of entries) {
        if (isIntersecting) inView.add(target);
        else inView.delete(target);
        if (reduceMotion.matches || readerControlled.has(target)) continue;
        if (isIntersecting && target.paused) run(target, "play");
        else if (!isIntersecting && !target.paused) run(target, "pause");
      }
    }, { threshold: 0.6 });
    for (const video of clips) {
      for (const type of ["play", "pause"]) {
        video.addEventListener(type, () => { if (!ours.delete(video)) readerControlled.add(video); });
      }
      seen.observe(video);
    }
    reduceMotion.addEventListener("change", () => {
      for (const video of clips) {
        if (readerControlled.has(video)) continue;
        if (reduceMotion.matches && !video.paused) run(video, "pause");
        else if (!reduceMotion.matches && video.paused && inView.has(video)) run(video, "play");
      }
    });
  }

  const navy = document.getElementById("mdbook-theme-navy");
  if (navy) navy.textContent = "Dark";

  const buttons = document.querySelector("#mdbook-menu-bar .right-buttons");
  if (buttons && typeof path_to_root === "string") {
    const home = document.createElement("a");
    home.className = "lo-home";
    home.href = `${path_to_root}../`;
    home.title = "Surjection website";
    const mark = document.createElement("img");
    mark.src = `${path_to_root}../img/mark.svg`;
    mark.alt = "";
    home.append(mark, "Home");
    buttons.prepend(home);
  }
})();
