/** One repo being read. Make a new one for each. */
export class Reader {
  /**
   * `module` is the compiled `strata.wasm`. `progress` is told how many of the
   * pack's objects are read (stage 0), then how many of its commits (stage 1).
   */
  constructor(
    module: WebAssembly.Module,
    progress?: (stage: 0 | 1, done: number, of: number) => void,
  );
  /**
   * Takes the next piece of git's answer to a protocol v2 `fetch`. Throws when
   * the answer is an error or not a pack.
   */
  receive(piece: Uint8Array): void;
  /** Reads the pack received. Throws when it is damaged or incomplete. */
  draw(about: About): Section;
}

/** What the pack does not say about the repo. */
export interface About {
  name: string;
  /** Where the repo is on the web, for links to its commits. */
  url: string | null;
  /** The commit to read up to, in hex. */
  head: string;
  /** The commit and name of each tag. */
  tags: [commit: string, name: string][];
}

/** The same as `strata data` writes. */
export interface Section {
  name: string;
  url?: string;
  /** The commit the section was cut at. */
  head: string;
  /** The top-level directories, small ones together as `other`. */
  parts: string[];
  /** One for each commit on the main line, oldest first. */
  beds: Bed[];
  /** Oldest first. */
  ages: Age[];
  /** For each bed, triples of a bed, a part, and the lines it gained or lost then. */
  changes: number[][];
  /** The bed and version of each release. */
  releases: [bed: number, version: string][];
  finds: Find[];
}

export interface Bed {
  /** The short commit id. */
  id: string;
  /** Unix seconds, never earlier than the bed below. */
  time: number;
  subject: string;
}

/** A day, week, month, quarter, or year of beds. */
export interface Age {
  name: string;
  /** The name without what the ones around it make clear. */
  short: string;
  /** Its first bed. It lasts until the next age's. */
  first: number;
}

/** A line from an old bed that is still in the code. */
export interface Find {
  bed: number;
  part: number;
  path: string;
  line: number;
  text: string;
}

/** The name of the browser cache in which the page in `web/` keeps the sections it drew. */
export const SECTIONS: string;
