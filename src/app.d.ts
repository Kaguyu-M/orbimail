// Events of the page itself, sent by the keyboard shortcuts to the view on screen.
import "svelte/elements";
declare module "svelte/elements" {
  interface SvelteWindowAttributes {
    "onorbimail-send"?: () => void;
    "onorbimail-later"?: () => void;
    "onorbimail-print"?: () => void;
    "onorbimail-summary"?: () => void;
  }
}
