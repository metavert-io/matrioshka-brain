// The Brain Cam's 3D scene: a matrioshka brain. Nested shells (built with
// Daedala: braincam/scenes/matrioshka.ts) round a star; every coin the brain
// knows is a light on the shell of its tier; events play as comets, beams,
// ripples, sparkles, a research spotlight and System 1's bolts; its heartbeat
// pulses on the inner shell (`beat`), and a ring of dots round each new coin
// counts down to its first look (`setWaiting`). three.js on
// WebGPU, falling back to WebGL2 by itself. A point on the canvas picks the
// nearest coin (`pick`); a hovered coin grows; one shell can be highlighted.
import * as THREE from 'three/webgpu'
import { abs, attribute, color, dot, exp, float, length, max, mix, mx_noise_float, normalView, positionLocal, pow, sin, smoothstep, time, uniform, uv, vec3, pass } from 'three/tsl'
import { bloom } from 'three/addons/tsl/display/BloomNode.js'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
import { SHELL, coinPos, radiusOf, type Coin, type Shot, type Tier } from './mind.ts'

const GOLD = new THREE.Color('#f6b24a')
const TEAL = new THREE.Color('#38d9c8')
const BLUE = new THREE.Color('#6d86ff')
const GREEN = new THREE.Color('#5cf08a')
const RED = new THREE.Color('#ff5a5a')
const WHITE = new THREE.Color('#ffffff')

/** A coin's resting colour by tier (values over 1 bloom). */
function tierColor(c: Coin): THREE.Color {
  return c.tier === 'hot' ? new THREE.Color(1.5, 0.95, 0.3) : c.tier === 'warm' ? new THREE.Color(0.18, 0.8, 0.72) : new THREE.Color(0.22, 0.3, 0.85)
}

type CoinState = { coin: Coin; pos: THREE.Vector3; from: THREE.Vector3; to: THREE.Vector3; moveT: number; flash: THREE.Color | null; flashT: number; dim: number }

type Fx = { obj: THREE.Object3D; t: number; life: number; tick: (k: number, dt: number) => void; dispose?: () => void }

export type Quality = 'high' | 'low'

export type FrameInfo = { focus: { x: number; y: number; on: boolean } | null }

const easeInOut = (k: number) => (k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2)

/** Heartbeat sparks in the pool; how long one glows (s). */
const SPARKS = 48
const SPARK_LIFE = 0.9
/** Countdown rings: at most this many coins, this many dots each. */
const RING_MAX = 12
const RING_DOTS = 24

export class BrainScene {
  renderer: THREE.WebGPURenderer
  scene = new THREE.Scene()
  camera = new THREE.PerspectiveCamera(38, 16 / 9, 0.05, 200)
  pipeline: THREE.RenderPipeline
  onFrame: ((f: FrameInfo) => void) | null = null
  backend: 'webgpu' | 'webgl' = 'webgl'

  private clock = new THREE.Timer()
  private coins = new Map<string, CoinState>()
  private coinMesh: THREE.InstancedMesh | null = null
  private coinOrder: string[] = []
  private fx: Fx[] = []
  private uS1 = uniform(0.5)
  private uRipple = uniform(2.0)
  private uFlash = uniform(0.0)
  private uBeat = uniform(0.0)
  private sparks: THREE.InstancedMesh | null = null
  private sparkAt: { dir: THREE.Vector3; t: number }[] = []
  private sparkNext = 0
  private rings: THREE.InstancedMesh | null = null
  private waiting: { pool: string; graduated: number; due: number }[] = []
  private fuelRing: THREE.Mesh | null = null
  private fuelShare = -1
  private focusPool: string | null = null
  private focusUntil = 0
  private orbit = 0.6
  // The camera moves round the brain, never through it: a direction and a
  // distance, eased separately.
  private camDir = new THREE.Vector3(0, 2.6, 8.6).normalize()
  private camR = Math.hypot(2.6, 8.6)
  private camLook = new THREE.Vector3()
  private reduced: boolean
  private disposed = false
  private hovered: string | null = null
  private lit: Tier | null = null
  private size = { w: 1, h: 1 }

  private constructor(renderer: THREE.WebGPURenderer, reduced: boolean) {
    this.renderer = renderer
    this.reduced = reduced
    this.pipeline = new THREE.RenderPipeline(renderer)
  }

  /** `bloom`: the glow's resolution as a share of the scene's (0.5 by
   * default; 0 leaves the glow out). `lite` (the broadcast, drawn in
   * software): the shells' struts draw their front faces only, twice as
   * bright, which looks the same (a strut is a closed tube, so its back faces
   * cover the same pixels) at about half their cost. */
  static async create(canvas: HTMLCanvasElement, opts: { quality?: Quality; reducedMotion?: boolean; assets?: string; bloom?: number; lite?: boolean } = {}): Promise<BrainScene> {
    const renderer = new THREE.WebGPURenderer({ canvas, antialias: opts.quality !== 'low', alpha: false })
    await renderer.init()
    const s = new BrainScene(renderer, !!opts.reducedMotion)
    s.backend = (renderer.backend as { isWebGPUBackend?: boolean }).isWebGPUBackend ? 'webgpu' : 'webgl'
    renderer.setClearColor(new THREE.Color('#03040a'), 1)
    // Highlights roll off instead of clipping to white.
    renderer.toneMapping = THREE.ACESFilmicToneMapping
    renderer.toneMappingExposure = 1.05
    s.build()
    await s.loadShells(opts.assets ?? '/braincam', !!opts.lite)
    const scenePass = pass(s.scene, s.camera)
    const out = scenePass.getTextureNode('output')
    const glow = opts.bloom ?? 0.5
    if (glow > 0) {
      const b = bloom(out, opts.quality === 'low' ? 0.55 : 0.75, 0.45, 0.55)
      b.setResolutionScale(glow)
      s.pipeline.outputNode = out.add(b)
    } else s.pipeline.outputNode = out
    s.camera.position.copy(s.camDir).multiplyScalar(s.camR)
    s.camera.lookAt(0, 0, 0)
    renderer.setAnimationLoop(() => s.frame())
    return s
  }

  // ---- the static scene ----

  private build() {
    // The star.
    const star = new THREE.Mesh(new THREE.SphereGeometry(0.28, 64, 32), new THREE.MeshBasicNodeMaterial())
    const n = mx_noise_float(positionLocal.mul(5).add(vec3(0, time.mul(0.35), 0)))
    ;(star.material as THREE.MeshBasicNodeMaterial).colorNode = mix(color('#ff7a1a'), color('#fff2d0'), smoothstep(-0.2, 0.6, n)).mul(2.4)
    this.scene.add(star)
    const halo = new THREE.Mesh(new THREE.SphereGeometry(0.62, 48, 24), new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }))
    // Brightest at the middle, fading to nothing at the edge.
    const facing = pow(abs(dot(normalView, vec3(0, 0, 1))), 3)
    ;(halo.material as THREE.MeshBasicNodeMaterial).colorNode = color('#ff8c2a').mul(facing.mul(0.7)).mul(float(1).add(this.uFlash.mul(1.5)))
    this.scene.add(halo)

    // Stars far away.
    const starPts: number[] = []
    for (let i = 0; i < 2600; i++) {
      const z = Math.random() * 2 - 1
      const a = Math.random() * Math.PI * 2
      const r = 60 + Math.random() * 30
      const s = Math.sqrt(1 - z * z)
      starPts.push(Math.cos(a) * s * r, z * r, Math.sin(a) * s * r)
    }
    const sky = new THREE.BufferGeometry()
    sky.setAttribute('position', new THREE.Float32BufferAttribute(starPts, 3))
    const skyMat = new THREE.PointsNodeMaterial({ transparent: true, depthWrite: false })
    skyMat.colorNode = color('#9fb4ff').mul(0.55)
    this.scene.add(new THREE.Points(sky, skyMat))

    // System 1's heartbeat: a pool of sparks just outside the inner shell,
    // one lit per market event (`beat`).
    const sparks = new THREE.InstancedMesh(new THREE.IcosahedronGeometry(1, 0), new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }), SPARKS)
    sparks.instanceMatrix.setUsage(THREE.DynamicDrawUsage)
    const hidden = new THREE.Matrix4().makeScale(0, 0, 0)
    for (let i = 0; i < SPARKS; i++) {
      sparks.setMatrixAt(i, hidden)
      sparks.setColorAt(i, GOLD)
      this.sparkAt.push({ dir: new THREE.Vector3(), t: Infinity })
    }
    sparks.renderOrder = 2
    sparks.frustumCulled = false
    this.sparks = sparks
    this.scene.add(sparks)

    // The countdown rings: RING_DOTS dots round each coin waiting for its
    // first look, the share still to wait lit (`setWaiting`).
    const rings = new THREE.InstancedMesh(new THREE.IcosahedronGeometry(1, 0), new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }), RING_MAX * RING_DOTS)
    rings.instanceMatrix.setUsage(THREE.DynamicDrawUsage)
    for (let i = 0; i < RING_MAX * RING_DOTS; i++) {
      rings.setMatrixAt(i, hidden)
      rings.setColorAt(i, TEAL)
    }
    rings.count = 0
    rings.renderOrder = 2
    rings.frustumCulled = false
    this.rings = rings
    this.scene.add(rings)

    // The fuel ring's track.
    const track = new THREE.Mesh(new THREE.TorusGeometry(SHELL.outer * 1.16, 0.004, 6, 256), new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }))
    ;(track.material as THREE.MeshBasicNodeMaterial).colorNode = color('#f6b24a').mul(0.12)
    track.rotation.x = Math.PI / 2
    this.scene.add(track)
  }

  private async loadShells(base: string, lite: boolean) {
    const loader = new GLTFLoader()
    const [shells, cortex, filaments] = await Promise.all(['shells', 'cortex', 'filaments'].map((f) => loader.loadAsync(`${base}/${f}.glb`)))
    const additive = () => new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, side: THREE.DoubleSide })

    // Shells: colour by shell, panels fainter; a slow shimmer; the liquidity
    // ripple sweeps from pole to pole.
    const shellMat = additive()
    const shell = attribute('_shell', 'float')
    const kind = attribute('_kind', 'float')
    const hue = mix(mix(vec3(GOLD.r, GOLD.g, GOLD.b), vec3(TEAL.r, TEAL.g, TEAL.b), smoothstep(0.5, 1.0, shell)), vec3(BLUE.r, BLUE.g, BLUE.b), smoothstep(1.5, 2.0, shell))
    const lat = positionLocal.y.div(max(length(positionLocal), 0.001))
    const front = this.uRipple.mul(2.4).sub(1.2)
    const ripple = exp(lat.sub(front).mul(5).pow(2).negate()).mul(1.1)
    const shimmer = mx_noise_float(positionLocal.mul(1.6).add(vec3(time.mul(0.05), 0, 0))).mul(0.35).add(1)
    const strut = mix(float(0.13), float(0.035), kind)
    shellMat.colorNode = hue.mul(strut.mul(shimmer).add(ripple.mul(float(1).sub(kind.mul(0.6)))))
    // Additive layers draw after the cortex, so it never covers what's in front of it.
    const meshes: THREE.Mesh[] = []
    shells.scene.traverse((o) => {
      if ((o as THREE.Mesh).isMesh) meshes.push(o as THREE.Mesh)
    })
    for (const mesh of meshes) {
      mesh.material = shellMat
      mesh.renderOrder = 2
      if (lite) this.frontStruts(mesh, shellMat)
    }
    this.scene.add(shells.scene)

    // The cortex: a dark, nearly opaque skin round the star whose grooves
    // glow with System 1's activity (and flash with its decisions); the star
    // shows faintly through it.
    const cortexMat = new THREE.MeshBasicNodeMaterial({ transparent: true, depthWrite: true, side: THREE.FrontSide })
    const groove = pow(attribute('color', 'vec3').x, 2)
    const flicker = mx_noise_float(positionLocal.mul(7).add(vec3(0, 0, time.mul(1.7)))).mul(0.5).add(0.5)
    const glow = this.uS1.mul(flicker.mul(1.4).add(0.25)).add(0.06)
    const edge = pow(float(1).sub(abs(dot(normalView, vec3(0, 0, 1)))), 3)
    cortexMat.colorNode = vec3(0.035, 0.02, 0.014)
      .add(vec3(GOLD.r, GOLD.g, GOLD.b).mul(groove.mul(glow).mul(0.95)))
      .add(vec3(1, 0.5, 0.15).mul(this.uFlash.mul(groove).mul(1.2)))
      .add(vec3(GOLD.r, GOLD.g, GOLD.b).mul(this.uBeat.mul(groove).mul(0.7)))
      .add(vec3(GOLD.r, GOLD.g, GOLD.b).mul(edge.mul(0.22)))
    cortexMat.opacityNode = float(0.86).add(groove.mul(0.14))
    cortex.scene.traverse((o) => {
      if ((o as THREE.Mesh).isMesh) {
        ;(o as THREE.Mesh).material = cortexMat
        o.renderOrder = 1
      }
    })
    this.scene.add(cortex.scene)

    // Filaments: pulses run outward from the cortex, faster when System 1 is busy.
    const filMat = additive()
    const r = length(positionLocal)
    const pulse = pow(sin(r.mul(16).sub(time.mul(this.uS1.mul(3).add(0.6)))).mul(0.5).add(0.5), 10)
    filMat.colorNode = vec3(TEAL.r, TEAL.g, TEAL.b).mul(pulse.mul(1.1).add(0.05))
    filaments.scene.traverse((o) => {
      if ((o as THREE.Mesh).isMesh) {
        ;(o as THREE.Mesh).material = filMat
        o.renderOrder = 2
      }
    })
    this.scene.add(filaments.scene)
  }

  /** The shells' struts (`_kind` 0) on their own, front faces only and
   * twice as bright; the panels (1) stay as they were, both sides. */
  private frontStruts(mesh: THREE.Mesh, panelMat: THREE.MeshBasicNodeMaterial) {
    const g = mesh.geometry
    const k = g.getAttribute('_kind')
    const idx = g.getIndex()
    if (!k || !idx) return
    const struts: number[] = []
    const panels: number[] = []
    for (let i = 0; i < idx.count; i += 3) {
      const a = idx.getX(i)
      const b = idx.getX(i + 1)
      const c = idx.getX(i + 2)
      ;(k.getX(a) < 0.5 && k.getX(b) < 0.5 && k.getX(c) < 0.5 ? struts : panels).push(a, b, c)
    }
    const strutMat = new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, side: THREE.FrontSide })
    strutMat.colorNode = panelMat.colorNode!.mul(2)
    const pg = g.clone()
    pg.setIndex(panels)
    g.setIndex(struts)
    mesh.material = strutMat
    const pm = new THREE.Mesh(pg, panelMat)
    pm.renderOrder = 2
    pm.position.copy(mesh.position)
    pm.quaternion.copy(mesh.quaternion)
    pm.scale.copy(mesh.scale)
    mesh.parent?.add(pm)
  }

  // ---- data ----

  /** The coins as the feed gives them; a coin whose tier changed travels. */
  setCoins(list: Coin[]) {
    const keep = new Set(list.map((c) => c.pool))
    for (const c of list) {
      const target = new THREE.Vector3(...coinPos(c))
      const s = this.coins.get(c.pool)
      if (!s) {
        this.coins.set(c.pool, { coin: c, pos: target.clone(), from: target.clone(), to: target.clone(), moveT: 1, flash: null, flashT: 0, dim: 0 })
      } else if (s.coin.tier !== c.tier) {
        s.from.copy(s.pos)
        s.to.copy(target)
        s.moveT = 0
        s.coin = c
      } else {
        s.coin = c
      }
    }
    for (const k of [...this.coins.keys()]) if (!keep.has(k)) this.coins.delete(k)
    this.rebuildCoins()
  }

  private rebuildCoins() {
    const n = this.coins.size
    if (this.coinMesh && this.coinMesh.count === n) {
      this.coinOrder = [...this.coins.keys()]
      return
    }
    if (this.coinMesh) {
      this.scene.remove(this.coinMesh)
      this.coinMesh.geometry.dispose()
    }
    const mesh = new THREE.InstancedMesh(new THREE.IcosahedronGeometry(1, 1), new THREE.MeshBasicNodeMaterial(), Math.max(1, n))
    mesh.count = n
    mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage)
    for (let i = 0; i < n; i++) mesh.setColorAt(i, WHITE)
    this.coinMesh = mesh
    this.coinOrder = [...this.coins.keys()]
    this.scene.add(mesh)
  }

  /** The coin nearest a point on the canvas (x, y in 0..1 from its top
   * left) within `radius` CSS px, with where it shows; nearer the camera wins
   * a tie. */
  pick(x: number, y: number, radius = 16): { coin: Coin; x: number; y: number } | null {
    const { w, h } = this.size
    const p = new THREE.Vector3()
    let best: { coin: Coin; x: number; y: number; d: number; z: number } | null = null
    for (const s of this.coins.values()) {
      p.copy(s.pos).project(this.camera)
      if (p.z > 1 || p.z < -1) continue
      const px = (p.x + 1) / 2
      const py = (1 - p.y) / 2
      const d = Math.hypot((px - x) * w, (py - y) * h)
      const reach = radius * (s.coin.tier === 'hot' ? 1.4 : 1)
      if (d > reach) continue
      if (!best || d < best.d - 2 || (Math.abs(d - best.d) <= 2 && p.z < best.z)) best = { coin: s.coin, x: px, y: py, d, z: p.z }
    }
    return best && { coin: best.coin, x: best.x, y: best.y }
  }

  /** Where a coin shows on the canvas now (0..1 from its top left), or null. */
  where(pool: string): { x: number; y: number } | null {
    const s = this.coins.get(pool)
    if (!s) return null
    const p = s.pos.clone().project(this.camera)
    return p.z < 1 ? { x: (p.x + 1) / 2, y: (1 - p.y) / 2 } : null
  }

  /** The coin under the pointer, drawn larger (null: none). */
  hover(pool: string | null) {
    this.hovered = pool
  }

  /** One shell's coins brighter and the rest dimmed (null: all as usual). */
  highlight(tier: Tier | null) {
    this.lit = tier
  }

  setLevels(l: { s1: number; fuel: number }) {
    this.uS1.value = Math.max(0.04, Math.min(1, l.s1))
    const share = Math.round(Math.max(0, Math.min(1, l.fuel)) * 100) / 100
    if (share !== this.fuelShare) {
      this.fuelShare = share
      if (this.fuelRing) {
        this.scene.remove(this.fuelRing)
        this.fuelRing.geometry.dispose()
      }
      if (share > 0) {
        const ring = new THREE.Mesh(new THREE.TorusGeometry(SHELL.outer * 1.16, 0.012, 8, 256, share * Math.PI * 2), new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false }))
        ;(ring.material as THREE.MeshBasicNodeMaterial).colorNode = color('#f6b24a').mul(0.8)
        ring.rotation.x = Math.PI / 2
        this.fuelRing = ring
        this.scene.add(ring)
      } else this.fuelRing = null
    }
  }

  /** One market event System 1 received: a spark on the inner shell and a
   * flicker through the cortex's grooves. */
  beat() {
    const k = this.sparkNext++ % SPARKS
    const s = this.sparkAt[k]
    s.dir.set(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).normalize()
    s.t = 0
    this.uBeat.value = Math.min(1, (this.uBeat.value as number) + 0.45)
  }

  /** The coins waiting for their first look: `graduated` and `due` (unix ms). */
  setWaiting(list: { pool: string; graduated: number; due: number }[]) {
    this.waiting = list.slice(0, RING_MAX)
  }

  // ---- events ----

  private posOf(pool: string | null): THREE.Vector3 | null {
    if (!pool) return null
    const s = this.coins.get(pool)
    return s ? s.pos : null
  }

  private flashCoin(pool: string, c: THREE.Color, dim = 0) {
    const s = this.coins.get(pool)
    if (!s) return
    s.flash = c
    s.flashT = 0
    s.dim = dim
  }

  /** A visit to a coin in a quiet spell: a sparkle, and the camera on it for `ms`. */
  tour(pool: string, ms: number) {
    const p = this.posOf(pool)
    if (p) {
      this.addSparkle(p)
      this.flashCoin(pool, TEAL)
    }
    this.focus(pool, ms)
  }

  /** Looks at a coin for a while (or back at the whole brain). */
  focus(pool: string | null, ms = 4200) {
    this.focusPool = pool
    this.focusUntil = performance.now() + ms
  }

  play(shot: Shot) {
    switch (shot.kind) {
      case 'comet': {
        const s = this.coins.get(shot.pool)
        if (!s) return
        // In from the side the focus camera looks from (see frame()).
        const to = s.to.clone()
        const out = to.clone().normalize()
        const side = new THREE.Vector3().crossVectors(out, new THREE.Vector3(0, 1, 0))
        if (side.lengthSq() < 1e-4) side.set(1, 0, 0)
        side.normalize()
        const from = out.clone().multiplyScalar(4.2).addScaledVector(side, -2.4).add(new THREE.Vector3(0, 0.9, 0))
        s.pos.copy(from)
        s.from.copy(from)
        s.to.copy(to)
        s.moveT = 0
        this.flashCoin(shot.pool, WHITE)
        this.addTrail(shot.pool, WHITE)
        this.focus(shot.pool, 4800)
        break
      }
      case 'check': {
        const p = this.posOf(shot.pool)
        if (!p) return
        this.addBeam(p, shot.pass ? GREEN : RED)
        this.flashCoin(shot.pool, shot.pass ? GREEN : RED, shot.pass ? 0 : 0.6)
        this.focus(shot.pool)
        break
      }
      case 'move':
        this.addTrail(shot.pool, GOLD)
        this.focus(shot.pool, 4800)
        break
      case 'ripple':
        this.uRipple.value = 0
        this.focus(null)
        break
      case 'sparkle': {
        const p = this.posOf(shot.pool)
        if (!p) return
        this.addSparkle(p)
        this.flashCoin(shot.pool, TEAL)
        this.focus(shot.pool)
        break
      }
      case 'spotlight': {
        const p = this.posOf(shot.pool)
        if (p) this.addSpotlight(p)
        this.uFlash.value = 1
        this.focus(shot.pool, 6000)
        break
      }
      case 'flow': {
        // SOL into a watched pool: a green beam; out of it (or a drop): red.
        const p = this.posOf(shot.pool)
        if (!p) return
        this.addBeam(p, shot.inflow ? GREEN : RED)
        this.flashCoin(shot.pool, shot.inflow ? GREEN : RED, shot.inflow ? 0 : 0.4)
        this.focus(shot.pool)
        break
      }
      case 'bolt': {
        const p = this.posOf(shot.pool)
        if (!p) return
        this.addBolt(p)
        this.uFlash.value = 0.8
        this.flashCoin(shot.pool, shot.event.verdict === 'would step in' ? GREEN : GOLD)
        this.focus(shot.pool)
        break
      }
    }
  }

  private addFx(f: Fx) {
    f.obj.traverse((o) => (o.renderOrder = 2))
    this.scene.add(f.obj)
    this.fx.push(f)
  }

  private fxMat(c: THREE.Color, k: number) {
    const m = new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false })
    const u = uniform(k)
    m.colorNode = color(c).mul(u)
    return { m, u }
  }

  private addBeam(to: THREE.Vector3, c: THREE.Color) {
    const len = to.length()
    const geo = new THREE.CylinderGeometry(0.006, 0.012, len, 8, 1, true)
    geo.translate(0, len / 2, 0)
    const { m, u } = this.fxMat(c, 2.5)
    const mesh = new THREE.Mesh(geo, m)
    mesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), to.clone().normalize())
    this.addFx({ obj: mesh, t: 0, life: 1.6, tick: (k) => (u.value = 2.5 * (1 - k) ** 2), dispose: () => (geo.dispose(), m.dispose()) })
  }

  /** System 2's attention: a cone from outside the outer shell down onto the coin. */
  private addSpotlight(to: THREE.Vector3) {
    const len = Math.max(0.9, SHELL.outer * 1.12 - to.length())
    const geo = new THREE.ConeGeometry(0.34, len, 32, 1, true)
    geo.translate(0, -len / 2, 0)
    geo.rotateX(Math.PI)
    const m = new THREE.MeshBasicNodeMaterial({ transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, side: THREE.DoubleSide })
    const u = uniform(0)
    // A soft volume: brightest along its axis and at the coin, fading at its edges.
    const through = pow(abs(dot(normalView, vec3(0, 0, 1))), 2)
    m.colorNode = color('#ffd27a').mul(u).mul(through).mul(uv().y.mul(0.85).add(0.15)).mul(sin(uv().y.mul(30).sub(time.mul(4))).mul(0.25).add(0.75))
    const mesh = new THREE.Mesh(geo, m)
    mesh.position.copy(to)
    mesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), to.clone().normalize())
    mesh.renderOrder = 2
    this.addFx({ obj: mesh, t: 0, life: 6.5, tick: (k) => (u.value = 0.42 * Math.sin(Math.PI * k) ** 0.5), dispose: () => (geo.dispose(), m.dispose()) })
  }

  /** System 1 acting: forked arcs of light from the cortex out to the coin. */
  private addBolt(to: THREE.Vector3) {
    const dir = to.clone().normalize()
    const side = new THREE.Vector3().crossVectors(dir, new THREE.Vector3(0, 1, 0.3).normalize()).normalize()
    const up = new THREE.Vector3().crossVectors(dir, side)
    const group = new THREE.Group()
    const { m, u } = this.fxMat(new THREE.Color('#fff0b0'), 4)
    const geos: THREE.BufferGeometry[] = []
    for (let b = 0; b < 3; b++) {
      const a = (b / 3) * Math.PI * 2 + Math.random()
      const start = dir.clone().addScaledVector(side, Math.cos(a) * 0.55).addScaledVector(up, Math.sin(a) * 0.55).normalize().multiplyScalar(SHELL.inner * 0.97)
      const bend = start.clone().add(to).multiplyScalar(0.5).normalize().multiplyScalar(SHELL.inner * 1.32)
      const curve = new THREE.QuadraticBezierCurve3(start, bend, to)
      const pts: THREE.Vector3[] = []
      for (let i = 0; i <= 14; i++) {
        const j = i === 0 || i === 14 ? 0 : 0.035
        pts.push(curve.getPoint(i / 14).addScaledVector(side, (Math.random() - 0.5) * j).addScaledVector(up, (Math.random() - 0.5) * j))
      }
      const geo = new THREE.TubeGeometry(new THREE.CatmullRomCurve3(pts), 48, 0.01, 5, false)
      geos.push(geo)
      group.add(new THREE.Mesh(geo, m))
    }
    group.renderOrder = 2
    this.addFx({ obj: group, t: 0, life: 2.0, tick: (k) => (u.value = 3.2 * (1 - k) ** 1.5 * (0.6 + 0.4 * Math.sin(k * 70))), dispose: () => (geos.forEach((g) => g.dispose()), m.dispose()) })
  }

  private addSparkle(at: THREE.Vector3) {
    const n = 28
    const mesh = new THREE.InstancedMesh(new THREE.IcosahedronGeometry(1, 0), this.fxMat(TEAL, 2).m, n)
    const dirs = Array.from({ length: n }, () => new THREE.Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).normalize())
    const mat4 = new THREE.Matrix4()
    this.addFx({
      obj: mesh,
      t: 0,
      life: 1.6,
      tick: (k) => {
        const s = 0.012 * (1 - k)
        for (let i = 0; i < n; i++) {
          mat4.makeScale(s, s, s).setPosition(at.clone().addScaledVector(dirs[i], 0.05 + k * 0.32))
          mesh.setMatrixAt(i, mat4)
        }
        mesh.instanceMatrix.needsUpdate = true
      },
      dispose: () => mesh.geometry.dispose(),
    })
  }

  /** A trail that follows a coin while it travels. */
  private addTrail(pool: string, c: THREE.Color) {
    const n = 36
    const mesh = new THREE.InstancedMesh(new THREE.IcosahedronGeometry(1, 0), this.fxMat(c, 1.6).m, n)
    const hist: THREE.Vector3[] = []
    const mat4 = new THREE.Matrix4()
    this.addFx({
      obj: mesh,
      t: 0,
      life: 3.2,
      tick: (k) => {
        const p = this.posOf(pool)
        if (p) hist.unshift(p.clone())
        if (hist.length > n) hist.length = n
        for (let i = 0; i < n; i++) {
          const q = hist[Math.min(i, hist.length - 1)] ?? new THREE.Vector3(0, -999, 0)
          const s = 0.03 * (1 - i / n) * (1 - k * 0.6)
          mat4.makeScale(s, s, s).setPosition(q)
          mesh.setMatrixAt(i, mat4)
        }
        mesh.instanceMatrix.needsUpdate = true
      },
      dispose: () => mesh.geometry.dispose(),
    })
  }

  // ---- the frame ----

  private frame() {
    if (this.disposed) return
    this.clock.update()
    const dt = Math.min(0.05, this.clock.getDelta())
    const now = performance.now()

    // Coins: travel, flash, colour.
    if (this.coinMesh) {
      const m = new THREE.Matrix4()
      const col = new THREE.Color()
      this.coinOrder.forEach((key, i) => {
        const s = this.coins.get(key)
        if (!s) return
        if (s.moveT < 1) {
          s.moveT = Math.min(1, s.moveT + dt / 2.6)
          s.pos.lerpVectors(s.from, s.to, easeInOut(s.moveT))
        }
        s.flashT += dt
        s.dim = Math.max(0, s.dim - dt * 0.05)
        const base = tierColor(s.coin)
        col.copy(base).multiplyScalar(1 - s.dim * 0.7)
        let size = s.coin.tier === 'hot' ? 0.05 : s.coin.tier === 'warm' ? 0.032 : 0.022
        if (s.flash && s.flashT < 2.4) {
          const k = 1 - s.flashT / 2.4
          col.lerp(s.flash.clone().multiplyScalar(3), k)
          size *= 1 + 1.8 * k
        }
        if (key === this.focusPool) size *= 1.4
        if (key === this.hovered) size *= 1.8
        if (this.lit) {
          if (s.coin.tier === this.lit) size *= 1.5
          else col.multiplyScalar(0.15)
        }
        m.makeScale(size, size, size).setPosition(s.pos)
        this.coinMesh!.setMatrixAt(i, m)
        this.coinMesh!.setColorAt(i, col)
      })
      this.coinMesh.instanceMatrix.needsUpdate = true
      if (this.coinMesh.instanceColor) this.coinMesh.instanceColor.needsUpdate = true
    }

    // Effects.
    this.fx = this.fx.filter((f) => {
      f.t += dt
      const k = Math.min(1, f.t / f.life)
      f.tick(k, dt)
      if (k >= 1) {
        this.scene.remove(f.obj)
        f.dispose?.()
        return false
      }
      return true
    })
    this.uRipple.value = Math.min(2, (this.uRipple.value as number) + dt / 5)
    this.uFlash.value = Math.max(0, (this.uFlash.value as number) - dt * 0.6)
    this.uBeat.value = Math.max(0, (this.uBeat.value as number) - dt * 2.2)
    this.tickSparks(dt)
    this.tickRings(Date.now())

    // The camera: a slow orbit, or a look at the coin in focus.
    this.orbit += dt * (this.reduced ? 0.015 : 0.045)
    // The camera aims where the coin is going; its label follows the coin.
    const st = now < this.focusUntil && this.focusPool ? this.coins.get(this.focusPool) : undefined
    const focus = st ? st.to : null
    const wantPos = new THREE.Vector3()
    const wantLook = new THREE.Vector3()
    if (focus) {
      // From outside the outer shell, a little to the side of the coin, so a
      // beam or cone to it is seen in profile and the brain stays in frame.
      const out = focus.clone().normalize()
      const side = new THREE.Vector3().crossVectors(out, new THREE.Vector3(0, 1, 0))
      if (side.lengthSq() < 1e-4) side.set(1, 0, 0)
      side.normalize()
      // A slow drift round the coin while it is in focus, so the view keeps moving.
      const drift = this.reduced ? 0 : 0.22 * Math.sin(now / 4200)
      const ang = 0.62 + drift
      wantPos.copy(out).multiplyScalar(Math.cos(ang)).addScaledVector(side, Math.sin(ang)).add(new THREE.Vector3(0, 0.18 + 0.1 * drift, 0)).normalize().multiplyScalar(6.2)
      wantLook.copy(focus).multiplyScalar(0.5)
    } else {
      wantPos.set(Math.cos(this.orbit) * 8.6, 2.4 + Math.sin(this.orbit * 0.6) * 1.2, Math.sin(this.orbit) * 8.6)
    }
    const k = 1 - Math.exp(-dt * (this.reduced ? 0.6 : 1.3))
    const wantDir = wantPos.clone().normalize()
    this.camDir.lerp(wantDir, k)
    // Straight across: step round the side instead of through the middle.
    if (this.camDir.lengthSq() < 0.04) this.camDir.add(new THREE.Vector3(0, 1, 0).cross(wantDir).multiplyScalar(0.3))
    this.camDir.normalize()
    this.camR += (wantPos.length() - this.camR) * k
    this.camLook.lerp(wantLook, k)
    this.camera.position.copy(this.camDir).multiplyScalar(this.camR)
    this.camera.lookAt(this.camLook)

    this.pipeline.render()

    if (this.onFrame) {
      let info: FrameInfo['focus'] = null
      if (st) {
        const p = st.pos.clone().project(this.camera)
        info = { x: (p.x + 1) / 2, y: (1 - p.y) / 2, on: p.z < 1 }
      }
      this.onFrame({ focus: info })
    }
  }

  private tickSparks(dt: number) {
    const m = this.sparks
    if (!m) return
    const mat = new THREE.Matrix4()
    const col = new THREE.Color()
    let any = false
    this.sparkAt.forEach((s, i) => {
      if (s.t > SPARK_LIFE) return
      s.t += dt
      any = true
      const k = Math.min(1, s.t / SPARK_LIFE)
      const size = k >= 1 ? 0 : 0.03 * (1 - k) * (0.6 + 0.4 * Math.sin(Math.PI * Math.min(1, k * 4)))
      mat.makeScale(size, size, size).setPosition(s.dir.clone().multiplyScalar(SHELL.inner * (1.04 + 0.1 * k)))
      m.setMatrixAt(i, mat)
      m.setColorAt(i, col.copy(GOLD).multiplyScalar(3.2 * (1 - k)))
    })
    if (any) {
      m.instanceMatrix.needsUpdate = true
      if (m.instanceColor) m.instanceColor.needsUpdate = true
    }
  }

  private tickRings(nowMs: number) {
    const m = this.rings
    if (!m) return
    const mat = new THREE.Matrix4()
    const col = new THREE.Color()
    const right = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 0)
    const up = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 1)
    let n = 0
    const pulse = 0.5 + 0.5 * Math.sin(nowMs / 160)
    for (const w of this.waiting) {
      const s = this.coins.get(w.pool)
      if (!s) continue
      const span = Math.max(1, w.due - w.graduated)
      const left = Math.min(1, Math.max(0, (w.due - nowMs) / span))
      const lit = Math.ceil(left * RING_DOTS)
      const r = s.coin.tier === 'hot' ? 0.2 : 0.16
      for (let d = 0; d < RING_DOTS; d++) {
        const a = Math.PI / 2 - (d / RING_DOTS) * Math.PI * 2
        const p = s.pos.clone().addScaledVector(right, Math.cos(a) * r).addScaledVector(up, Math.sin(a) * r)
        const on = d < lit
        const head = on && d === lit - 1
        const size = head ? 0.016 + 0.006 * pulse : on ? 0.012 : 0.008
        mat.makeScale(size, size, size).setPosition(p)
        m.setMatrixAt(n, mat)
        // Due (nothing left to wait): every dot pulses.
        const k = left <= 0 ? 1.2 + 1.6 * pulse : head ? 3.2 : on ? 1.8 : 0.28
        m.setColorAt(n, col.copy(TEAL).multiplyScalar(k))
        n++
      }
    }
    m.count = n
    if (n) {
      m.instanceMatrix.needsUpdate = true
      if (m.instanceColor) m.instanceColor.needsUpdate = true
    }
  }

  /** Stops drawing (a hidden tab); `resume` starts again without a jump. */
  pause() {
    this.renderer.setAnimationLoop(null)
  }

  resume() {
    if (this.disposed) return
    this.clock.reset()
    this.renderer.setAnimationLoop(() => this.frame())
  }

  resize(w: number, h: number, dpr: number) {
    this.size = { w: Math.max(1, w), h: Math.max(1, h) }
    this.renderer.setPixelRatio(dpr)
    this.renderer.setSize(w, h, false)
    this.camera.aspect = w / Math.max(1, h)
    this.camera.updateProjectionMatrix()
  }

  dispose() {
    this.disposed = true
    this.renderer.setAnimationLoop(null)
    for (const f of this.fx) f.dispose?.()
    this.scene.traverse((o) => {
      const m = o as THREE.Mesh
      m.geometry?.dispose()
    })
    this.renderer.dispose()
  }
}

export { radiusOf }
