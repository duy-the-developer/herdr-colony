// code-colony: Code Colony's map in a pane, through Herdr Colony's native_web
// element (macOS, on unless settings.json sets "native_views": false).
//
// On every start the Code Colony server writes its page URL, access token
// included, to ~/.cache/codecolony/url. The file is read every 2 s, so a
// restarted server's new URL takes over the pane.

import { View, div } from "gpui-kit";
import { native_web } from "gpui-component";
import { home, readTextFile, theme } from "herdr";

const urlFile = () => `${home()}/.cache/codecolony/url`;

export default class CodeColony extends View {
  init(_props, cx) {
    this.url = null;
    this.load(cx);
    cx.timer.every(2000, (cx) => this.load(cx));
  }

  load(cx) {
    cx.spawn(async (cx) => {
      const url = (await readTextFile(urlFile()))?.trim() || null;
      if (url !== this.url) {
        this.url = url;
        cx.notify();
      }
    });
  }

  render() {
    const t = theme();
    const note = (text) => div().size_full().bg(t.surface).p(16).text_color(t.muted).child(text);
    if (!this.url) return note(`Waiting for Code Colony: start its server, which writes its address to ${urlFile()}.`);
    try {
      return div().size_full().child(native_web(this.url));
    } catch (error) {
      return note(String(error?.message ?? error));
    }
  }
}
