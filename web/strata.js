// The library in WebAssembly (src/wasm.rs), which reads a repo from the pack
// that git's own protocol sends.

/** The browser cache the page keeps the sections it drew in. */
export const SECTIONS = "sections";

const text = new TextDecoder();
const bytes = new TextEncoder();

/**
 * One repo being read. `module` is a compiled strata.wasm. `progress(stage,
 * done, of)` is told of the pack's objects in stage 0 and the commits in 1.
 */
export class Reader {
  constructor(module, progress = () => {}) {
    const instance = new WebAssembly.Instance(module, { page: { progress } });
    this.wasm = instance.exports;
  }

  /** Hands over the next piece of the server's answer. */
  receive(piece) {
    this.#call(this.wasm.receive, piece);
  }

  /** Reads what was received and gives the section, as `strata data` has it. */
  draw(about) {
    this.#call(this.wasm.draw, bytes.encode(JSON.stringify(about)));
    return JSON.parse(this.#output());
  }

  #call(call, input) {
    // The memory can have grown, and moved, since the last call.
    const at = this.wasm.input(input.length) >>> 0;
    new Uint8Array(this.wasm.memory.buffer, at, input.length).set(input);
    if (!call()) throw new Error(this.#output());
  }

  #output() {
    const at = this.wasm.output() >>> 0;
    return text.decode(new Uint8Array(this.wasm.memory.buffer, at, this.wasm.output_len()));
  }
}
