/**
 * Canonical AntiBuddy dual-buddy geometric logo tree.
 * Mirrors `plugin/assets/logo.svg` 1:1 (enforced by `ui/tests/footer_toast_view.test.ts`).
 */

export type SvgNodeSpec = readonly [
  tag: string,
  attrs: Readonly<Record<string, string | number>>,
  children?: readonly SvgNodeSpec[],
];

type GradientStopSpec = readonly [offset: string, color: string, opacity?: number | string];

function stopSpecs(stops: readonly GradientStopSpec[]): SvgNodeSpec[] {
  return stops.map(([offset, color, opacity]) =>
    opacity === undefined
      ? ["stop", { offset, "stop-color": color }]
      : ["stop", { offset, "stop-color": color, "stop-opacity": opacity }],
  );
}

export const BRAND_LOGO_CHILDREN: readonly SvgNodeSpec[] = [
  [
    "defs",
    {},
    [
      [
        "clipPath",
        { id: "tile-clip" },
        [["rect", { x: 6, y: 6, width: 116, height: 116, rx: 28 }]],
      ],
      [
        "radialGradient",
        { id: "tile-bg", cx: 44, cy: 36, r: 96, gradientUnits: "userSpaceOnUse" },
        stopSpecs([
          ["0%", "#1E2554"],
          ["52%", "#0E122B"],
          ["100%", "#060816"],
        ]),
      ],
      [
        "linearGradient",
        { id: "tile-rim", x1: 64, y1: 6, x2: 64, y2: 122, gradientUnits: "userSpaceOnUse" },
        stopSpecs([
          ["0%", "#A5F3FC", 0.28],
          ["45%", "#818CF8", 0.1],
          ["100%", "#FBBF24", 0.14],
        ]),
      ],
      [
        "linearGradient",
        { id: "buddy-cyan", x1: 24, y1: 92, x2: 72, y2: 28, gradientUnits: "userSpaceOnUse" },
        stopSpecs([
          ["0%", "#0284C7"],
          ["48%", "#22D3EE"],
          ["100%", "#A5F3FC"],
        ]),
      ],
      [
        "linearGradient",
        { id: "buddy-amber", x1: 56, y1: 42, x2: 104, y2: 96, gradientUnits: "userSpaceOnUse" },
        stopSpecs([
          ["0%", "#FDE68A"],
          ["48%", "#F59E0B"],
          ["100%", "#EA580C"],
        ]),
      ],
      [
        "linearGradient",
        { id: "bridge-glow", x1: 40, y1: 66, x2: 88, y2: 66, gradientUnits: "userSpaceOnUse" },
        stopSpecs([
          ["0%", "#22D3EE"],
          ["50%", "#F8FAFC"],
          ["100%", "#F59E0B"],
        ]),
      ],
      [
        "filter",
        { id: "soft-glow", x: "-30%", y: "-30%", width: "160%", height: "160%" },
        [["feGaussianBlur", { stdDeviation: 6 }]],
      ],
    ],
  ],
  ["rect", { x: 6, y: 6, width: 116, height: 116, rx: 28, fill: "url(#tile-bg)" }],
  [
    "g",
    { "clip-path": "url(#tile-clip)" },
    [
      [
        "g",
        { filter: "url(#soft-glow)" },
        [
          ["circle", { cx: 46, cy: 56, r: 22, fill: "#22D3EE", "fill-opacity": 0.22 }],
          ["circle", { cx: 82, cy: 70, r: 22, fill: "#F59E0B", "fill-opacity": 0.22 }],
        ],
      ],
      [
        "path",
        {
          d: "M26 94 C26 56 40 30 62 30 C74 30 82 38 85 51 L70 55 C68 47 64 43 58 43 C48 43 42 58 42 84 C42 91 37 96 31 96 C28 96 26 95 26 94 Z",
          fill: "url(#buddy-cyan)",
        },
      ],
      [
        "path",
        {
          d: "M44 76 C49 54 63 42 78 42 C94 42 102 56 102 84 C102 91 98 96 92 96 C87 96 84 92 84 85 C84 65 78 55 70 55 C62 55 57 64 54 78 L44 76 Z",
          fill: "url(#buddy-amber)",
        },
      ],
      ["circle", { cx: 52, cy: 64, r: 5.5, fill: "url(#bridge-glow)" }],
      ["circle", { cx: 76, cy: 64, r: 5.5, fill: "url(#bridge-glow)" }],
    ],
  ],
  [
    "rect",
    {
      x: 6.5,
      y: 6.5,
      width: 115,
      height: 115,
      rx: 27.5,
      stroke: "url(#tile-rim)",
      "stroke-width": 1,
    },
  ],
];
