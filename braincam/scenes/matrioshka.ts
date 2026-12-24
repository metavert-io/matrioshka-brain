// The Brain Cam's matrioshka: nested shells round a star, as the web view draws them (web/src/community/braincam/).
//
//   shells     three geodesic lattices (System 2's outer and middle shells, System 1's inner one), each a tube per edge,
//              with a scatter of collector panels on the outer two
//   cortex     the inner shell's skin, grooved like a brain coral (reaction-diffusion), as a 0..1 colour the view
//              lights where System 1 is busy
//   filaments  branching filaments grown from the inner shell out through the gap to the middle one (space
//              colonisation), the paths the view runs pulses along
//
// Radii are in scene units (the view scales them): inner 1.0, middle 1.75, outer 2.6.
//   npx daedala test scenes
//   npx daedala render scenes/matrioshka.ts shells --view persp
//   npm run build        cooks the three exports into out/ and copies them to ../web/public/braincam/
import { graph } from 'daedala';

const R = { inner: 1.0, middle: 1.75, outer: 2.6 };

export default graph('matrioshka', g => {
  // A geodesic sphere's edges as two-point polylines, and a share of its faces as inset panels.
  const lattice = (name: string, radius: number, level: number, panels: number, seed: number, mode: 'struts' | 'panels') =>
    g.generate(name, {
      seed,
      params: { radius, level, panels, shell: ({ inner: 0, middle: 1, outer: 2 } as any)[name.replace(/_.*/, '')], mode },
      code: ({ params, rand }) => {
        let q = 0;
        const R = () => rand(q++); // rand(i) hashes its index
        const t = (1 + Math.sqrt(5)) / 2;
        let V: number[][] = [
          [-1, t, 0], [1, t, 0], [-1, -t, 0], [1, -t, 0], [0, -1, t], [0, 1, t],
          [0, -1, -t], [0, 1, -t], [t, 0, -1], [t, 0, 1], [-t, 0, -1], [-t, 0, 1],
        ];
        let F: number[][] = [
          [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6],
          [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10],
          [8, 6, 7], [9, 8, 1],
        ];
        const norm = (v: number[]) => {
          const l = Math.hypot(v[0], v[1], v[2]);
          return [v[0] / l, v[1] / l, v[2] / l];
        };
        V = V.map(norm);
        for (let s = 0; s < params.level; s++) {
          const mid = new Map<string, number>();
          const m = (a: number, b: number) => {
            const k = a < b ? `${a}_${b}` : `${b}_${a}`;
            let i = mid.get(k);
            if (i === undefined) {
              i = V.length;
              V.push(norm([(V[a][0] + V[b][0]) / 2, (V[a][1] + V[b][1]) / 2, (V[a][2] + V[b][2]) / 2]));
              mid.set(k, i);
            }
            return i;
          };
          const next: number[][] = [];
          for (const [a, b, c] of F) {
            const ab = m(a, b), bc = m(b, c), ca = m(c, a);
            next.push([a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]);
          }
          F = next;
        }
        const P: number[] = [];
        const polys: number[][] = [];
        const closed: boolean[] = [];
        const shell: number[] = [];
        const kind: number[] = [];
        const add = (v: number[], r: number, k = 0) => {
          P.push(v[0] * r, v[1] * r, v[2] * r);
          shell.push(params.shell);
          kind.push(k);
          return P.length / 3 - 1;
        };
        const seen = new Set<string>();
        for (const f of F) {
          for (let e = 0; e < 3; e++) {
            const a = f[e], b = f[(e + 1) % 3];
            const k = a < b ? `${a}_${b}` : `${b}_${a}`;
            if (seen.has(k) || params.mode !== 'struts') continue;
            seen.add(k);
            polys.push([add(V[a], params.radius), add(V[b], params.radius)]);
            closed.push(false);
          }
          if (R() < params.panels && params.mode === 'panels') {
            const c = norm([(V[f[0]][0] + V[f[1]][0] + V[f[2]][0]) / 3, (V[f[0]][1] + V[f[1]][1] + V[f[2]][1]) / 3,
              (V[f[0]][2] + V[f[1]][2] + V[f[2]][2]) / 3]);
            const inset = (v: number[]) => norm([c[0] + (v[0] - c[0]) * 0.78, c[1] + (v[1] - c[1]) * 0.78, c[2] + (v[2] - c[2]) * 0.78]);
            const r = params.radius * 0.995;
            polys.push([add(inset(V[f[0]]), r, 1), add(inset(V[f[1]]), r, 1), add(inset(V[f[2]]), r, 1)]);
            closed.push(true);
          }
        }
        // shell: 0 inner, 1 middle, 2 outer; kind: 0 strut, 1 panel (the view colours by them).
        return { P, polys, closed, attribs: { shell: { type: 'f32', data: shell }, kind: { type: 'f32', data: kind } } };
      },
    });

  const outer = lattice('outer_struts', R.outer, 3, 0, 11, 'struts');
  const middle = lattice('middle_struts', R.middle, 3, 0, 12, 'struts');
  const inner = lattice('inner_struts', R.inner, 2, 0, 13, 'struts');
  const struts = g.sweep('struts', g.merge('lattices', [outer, middle, inner]), { radius: 0.006, divisions: 4, caps: false });
  const panels = g.merge('panels', [
    lattice('outer_panels', R.outer, 3, 0.16, 11, 'panels'),
    lattice('middle_panels', R.middle, 3, 0.1, 12, 'panels'),
  ]);
  g.assert('some_panels', panels, { expect: ['prims > 150', 'prims < 400'], values: ['prims'] });
  g.assert('struts_made', struts, { expect: ['prims > 15000'], values: ['points', 'prims'] });

  // The cortex: a fine sphere just inside the inner lattice, grooved by reaction-diffusion into Cd.
  const skin = g.subdivide('skin_fine', g.sphere('skin', { radius: R.inner * 0.97, rows: 64, cols: 128 }), { levels: 1 });
  const grooves = g.pattern('grooves', skin, { preset: 'maze', steps: 6000, seed: 4 });
  const cortex = g.wrangle('cortex', grooves, {
    reads: ['v'],
    writes: { Cd: 'f32x3' },
    code: ({ n, v, Cd }: any) => {
      for (let i = 0; i < n; i++) {
        const k = Math.min(1, Math.max(0, v[i] * 3));
        Cd[i * 3] = k;
        Cd[i * 3 + 1] = k;
        Cd[i * 3 + 2] = k;
      }
    },
  });
  // Filaments: roots on the inner shell, attraction points in the gap, grown outward.
  const roots = g.generate('roots', {
    seed: 21,
    params: { n: 28, r: R.inner },
    code: ({ params, rand }) => {
        let q = 0;
        const R = () => rand(q++); // rand(i) hashes its index
      const P: number[] = [];
      const parent: number[] = [];
      for (let i = 0; i < params.n; i++) {
        const z = R() * 2 - 1, a = R() * Math.PI * 2, s = Math.sqrt(1 - z * z);
        P.push(Math.cos(a) * s * params.r, z * params.r, Math.sin(a) * s * params.r);
        parent.push(-1);
      }
      return { P, attribs: { parent: { type: 'i32', data: parent } } };
    },
  });
  const gap = g.generate('gap', {
    seed: 22,
    params: { n: 1400, r0: R.inner * 1.08, r1: R.middle * 0.98 },
    code: ({ params, rand }) => {
        let q = 0;
        const R = () => rand(q++); // rand(i) hashes its index
      const P: number[] = [];
      for (let i = 0; i < params.n; i++) {
        const z = R() * 2 - 1, a = R() * Math.PI * 2, s = Math.sqrt(1 - z * z);
        const r = params.r0 + (params.r1 - params.r0) * Math.cbrt(R());
        P.push(Math.cos(a) * s * r, z * r, Math.sin(a) * s * r);
      }
      return { P };
    },
  });
  const grown = g.colonize('grown', [roots, gap], {
    step: 0.045, influence: 0.5, reach: 0.07, iterations: 60, tropism: 0, wander: 0.25, maxKids: 2, seed: 23,
  });
  const segments = g.generate('segments', [grown], {
    code: ({ input }: any) => {
      const gr = input(1);
      const n = gr.n;
      const par = gr.attr('parent');
      const P: number[] = [];
      const polys: number[][] = [];
      const radius: number[] = [];
      const depth = new Float32Array(n);
      for (let i = 0; i < n; i++) depth[i] = par[i] < 0 ? 0 : depth[par[i]] + 1;
      for (let i = 0; i < n; i++) {
        const p = par[i];
        if (p < 0) continue;
        const r = Math.max(0.002, 0.009 - depth[i] * 0.00025);
        P.push(gr.P[3 * p], gr.P[3 * p + 1], gr.P[3 * p + 2], gr.P[3 * i], gr.P[3 * i + 1], gr.P[3 * i + 2]);
        radius.push(r, r);
        polys.push([P.length / 3 - 2, P.length / 3 - 1]);
      }
      return { P, polys, closed: false, attribs: { radius: { type: 'f32', data: radius } } };
    },
  });
  const filaments = g.sweep('filaments', segments, { divisions: 3, caps: false });
  g.assert('filaments_grew', grown, { expect: ['points > 400'], values: ['points'] });

  g.export('shells_glb', g.merge('shells', [struts, panels]), { file: '../out/shells.glb', attributes: ['shell', 'kind'] });
  g.export('cortex_glb', cortex, { file: '../out/cortex.glb', attributes: [] });
  g.export('filaments_glb', filaments, { file: '../out/filaments.glb', attributes: [] });
});
