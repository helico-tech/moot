/** Helico's line icons: a 16 × 16 grid, 1.5 px stroke, no fill. Each is a list of paths. */
const PATHS = {
  hash: ["M6.5 2.5L5.5 13.5", "M10.5 2.5L9.5 13.5", "M3 6h10.5", "M2.5 10h10.5"],
  lock: ["M3.5 7.5h9v6h-9z", "M5.5 7.5V5.5a2.5 2.5 0 0 1 5 0v2"],
  plus: ["M8 3v10M3 8h10"],
  search: ["M7 2.5a4.5 4.5 0 1 1 0 9a4.5 4.5 0 0 1 0-9z", "M10.4 10.4L13.5 13.5"],
  "chevron-down": ["M4 6l4 4l4-4"],
  "chevron-right": ["M6 4l4 4l-4 4"],
  "chevron-left": ["M10 4l-4 4l4 4"],
  close: ["M4 4l8 8M12 4l-8 8"],
  check: ["M3 8.5l3.2 3L13 4.5"],
  more: ["M3.5 8h.01M8 8h.01M12.5 8h.01"],
  menu: ["M2.5 4h11M2.5 8h11M2.5 12h11"],
  user: ["M8 2.5a2.75 2.75 0 1 1 0 5.5a2.75 2.75 0 0 1 0-5.5z", "M3 13.5c.6-2.4 2.6-3.7 5-3.7s4.4 1.3 5 3.7"],
  users: ["M6 3a2.4 2.4 0 1 1 0 4.8A2.4 2.4 0 0 1 6 3z", "M1.8 13c.5-2.1 2.2-3.3 4.2-3.3s3.7 1.2 4.2 3.3", "M10.5 3.2a2.3 2.3 0 0 1 0 4.4", "M11.5 9.8c1.4.3 2.4 1.4 2.7 3.2"],
  link: ["M6.8 9.2l2.4-2.4", "M7.5 4.8l1-1a2.6 2.6 0 0 1 3.7 3.7l-1 1", "M8.5 11.2l-1 1a2.6 2.6 0 0 1-3.7-3.7l1-1"],
  copy: ["M5.5 5.5h7.5v8H5.5z", "M3 10.5V2.5h7.5"],
  edit: ["M10.8 2.7l2.5 2.5L6 12.5l-3.2.7l.7-3.2z", "M9.3 4.2l2.5 2.5"],
  leave: ["M6.5 2.5h-3v11h3", "M10 5l3 3l-3 3", "M13 8H6.5"],
  ban: ["M8 2.5a5.5 5.5 0 1 1 0 11a5.5 5.5 0 0 1 0-11z", "M4.1 4.1l7.8 7.8"],
  trash: ["M3 4.5h10", "M6.5 4.5V3h3v1.5", "M4.3 4.5l.6 8.5h6.2l.6-8.5"],
  archive: ["M2 3h12v3H2z", "M3.2 6v7.2h9.6V6", "M6.5 8.8h3"],
  settings: ["M2.5 4.5h5.5M12 4.5h1.5M2.5 11.5h1.5M8 11.5h5.5", "M10 2.8a1.7 1.7 0 1 1 0 3.4a1.7 1.7 0 0 1 0-3.4z", "M6 9.8a1.7 1.7 0 1 1 0 3.4a1.7 1.7 0 0 1 0-3.4z"],
  doc: ["M4 1.8h5l3 3v9.4H4z", "M6 8.5h4M6 11h4"],
  eye: ["M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8s-2.4 4.5-6.5 4.5S1.5 8 1.5 8z", "M8 6.2a1.8 1.8 0 1 1 0 3.6a1.8 1.8 0 0 1 0-3.6z"],
  "eye-off": ["M2.5 2.5l11 11", "M6.3 4a6.4 6.4 0 0 1 1.7-.5c4.1 0 6.5 4.5 6.5 4.5a11 11 0 0 1-1.6 2.2", "M10.7 11.8A6 6 0 0 1 8 12.5C3.9 12.5 1.5 8 1.5 8a11 11 0 0 1 2.6-3"],
  warning: ["M8 2l6.3 11.2H1.7z", "M8 6.5v3", "M8 11.4h.01"],
  info: ["M8 1.8a6.2 6.2 0 1 1 0 12.4a6.2 6.2 0 0 1 0-12.4z", "M8 7.2v4", "M8 4.8h.01"],
  clock: ["M8 1.8a6.2 6.2 0 1 1 0 12.4a6.2 6.2 0 0 1 0-12.4z", "M8 4.5V8l2.5 1.5"],
  "arrow-down": ["M8 2.5v11", "M3.5 9L8 13.5L12.5 9"],
  external: ["M9.5 2.5h4v4", "M13.5 2.5L7.5 8.5", "M11.5 9.5v4h-9v-9h4"],
  send: ["M2 8l12-5.5L9.5 14l-2-5z", "M7.5 9L14 2.5"],
  comment: ["M2.5 3h11v7.5h-6l-3 2.5v-2.5h-2z"],
  image: ["M2.5 3h11v10h-11z", "M2.5 11l3.5-3.5l3 3l2-2l2.5 2.5", "M10.5 5.8h.01"],
  smile: ["M8 2.5a5.5 5.5 0 1 1 0 11a5.5 5.5 0 0 1 0-11z", "M5.6 9.4a3 3 0 0 0 4.8 0", "M6 6.5h.01", "M10 6.5h.01"],
  device: ["M5 1.8h6a1 1 0 0 1 1 1v10.4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V2.8a1 1 0 0 1 1-1z", "M7.2 12h1.6"],
  screen: ["M2 3h12v8H2z", "M8 11v2.5M5.5 13.5h5"],
  sun: ["M8 5.2a2.8 2.8 0 1 1 0 5.6a2.8 2.8 0 0 1 0-5.6z", "M8 1.5v1.5M8 13v1.5M1.5 8H3M13 8h1.5M3.4 3.4l1 1M11.6 11.6l1 1M3.4 12.6l1-1M11.6 4.4l1-1"],
  moon: ["M12.8 9.8A5.5 5.5 0 0 1 6.2 3.2a5.5 5.5 0 1 0 6.6 6.6z"],
  play: ["M5 3l8 5l-8 5z"],
  bell: ["M8 2a4 4 0 0 1 4 4c0 3.2 1.3 4.6 1.5 5h-11C2.7 10.6 4 9.2 4 6a4 4 0 0 1 4-4z", "M6.6 13.5a1.6 1.6 0 0 0 2.8 0"],
  "bell-off": ["M2.5 2.5l11 11", "M5.6 2.8A4 4 0 0 1 12 6c0 1.6.3 2.7.7 3.5", "M4.1 5.3C4 9.2 2.7 10.6 2.5 11h8.5", "M6.6 13.5a1.6 1.6 0 0 0 2.8 0"],
  paperclip: ["M13.4 7.1l-6.1 6.1a3 3 0 0 1-4.24-4.24l6.4-6.4a1.5 1.5 0 0 1 2.12 2.12l-5.6 5.6"],
  at: ["M8 5.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 0 1 0-5z", "M10.5 5.5v3.2a1.6 1.6 0 0 0 3.2 0V8a5.7 5.7 0 1 0-2.3 4.6"],
  bot: ["M3.5 5.5h9a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1z", "M8 5.5V3", "M6 8.5v1M10 8.5v1"],
  webhook: ["M10.5 5.6A2.8 2.8 0 1 0 6.6 7.8L4.5 11.5", "M4.6 9a2.8 2.8 0 1 0 2.8 3.2h4.1", "M8 5l2.3 4a2.8 2.8 0 1 1-.4 4.5"],
  keyboard: ["M2.5 3.5h11a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1z", "M4.5 6.5h.01M8 6.5h.01M11.5 6.5h.01", "M5 9.5h6"],
  key: ["M5 7.5a2.8 2.8 0 1 1 0 5.6a2.8 2.8 0 0 1 0-5.6z", "M7 8.3l5.8-5.8", "M10 5.3l2.2 2.2"],
  download: ["M8 2.5v7.5", "M4.5 6.5L8 10l3.5-3.5", "M3 13.5h10"],
};

export type IconName = keyof typeof PATHS;
export const iconNames = Object.keys(PATHS) as IconName[];

type Props = { name: IconName; size?: 16 | 20 | 24; className?: string };

/** Decoration in the colour of the text around it: the control that holds it has the name. A class such as `size-5` wins over `size`. */
export function Icon({ name, size = 16, className = "" }: Props) {
  return (
    <svg
      className={`shrink-0 ${className}`}
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth={name === "more" ? 2 : 1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {PATHS[name].map((d) => <path key={d} d={d} />)}
    </svg>
  );
}
