// The pages' loose DOM for `tsc -p jsconfig.json`: an event's target is an
// element, and a looked-up element may be a form field, a dialog or a details.
interface Loose {
  [prop: string]: any;
  closest(selector: string): HTMLElement | null;
  satexAsk?: Promise<boolean> | null; satexDrop?: () => void; // a widget's open discard question, answered Discard (dialogs.js `discard`)
  satexBack?: () => void; satexClose?: (force?: boolean) => Promise<boolean>;
}
interface EventTarget extends Loose {}
interface Element extends Loose {}
interface Node { contains(other: EventTarget | null): boolean; data?: string; replaceWith?(...nodes: (Node | string)[]): void; classList?: DOMTokenList }
interface Window { SATEX_FILES: any; [name: `satex${string}`]: any }
interface Event { key?: string; inputType?: string; isComposing?: boolean }
interface Navigator { connection?: { saveData?: boolean; effectiveType?: string } }
interface Uint8ArrayConstructor { fromBase64?(text: string): Uint8Array }
interface Rec { [field: string]: any }
interface Navigator { deviceMemory?: number }
