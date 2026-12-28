// The orb: coloured light moving inside a ball of dark glass. The waves grow
// with the voice, spin while the words are being written, and turn red when
// something went wrong.

const VERTEX = `
attribute vec2 corner;
void main() {
  gl_Position = vec4(corner, 0.0, 1.0);
}`;

const FRAGMENT = `
precision highp float;
uniform vec2 size;
uniform float time;
uniform float level;  // loudness of the voice, 0 to 1
uniform float work;   // 0 while listening, 1 while writing
uniform float alarm;  // 1 when something went wrong
uniform float flash;  // 1 at the moment the text is in place

vec3 tint(int i) {
  if (i == 0) return vec3(0.05, 0.82, 0.68);  // teal
  if (i == 1) return vec3(1.00, 0.62, 0.10);  // marigold
  if (i == 2) return vec3(0.98, 0.24, 0.42);  // rose
  return vec3(0.22, 0.56, 1.00);              // sky
}

void main() {
  vec2 p = (gl_FragCoord.xy * 2.0 - size) / size.y;
  float r = length(p);
  float angle = atan(p.y, p.x);

  // The surface ripples a little with the voice.
  float ripple = sin(angle * 3.0 + time * 2.3) * 0.6 + sin(angle * 5.0 - time * 3.1) * 0.4;
  float radius = 0.60 + level * 0.055 + ripple * (0.003 + level * 0.010);
  float soft = 2.4 / size.y;
  float inside = smoothstep(radius + soft, radius - soft, r);

  // A ball shows its middle larger than its edge.
  vec2 q = p / radius;
  float depth = sqrt(max(0.0, 1.0 - dot(q, q)));
  q *= mix(1.12, 0.86, depth);

  // Listening: hills of light on both sides of a line, as if seen in water.
  vec3 waves = vec3(0.0);
  float taper = pow(max(0.0, 1.0 - q.x * q.x), 1.2);
  // Writing: the same lights circle the middle.
  vec3 spin = vec3(0.0);
  // Always there: a faint mist in the same colours.
  vec3 mist = vec3(0.0);
  for (int i = 0; i < 4; i++) {
    float n = float(i);
    float drift = sin(time * (0.55 + n * 0.13) + n * 2.1);
    float centre = -0.48 + n * 0.32 + drift * 0.22;
    float beat = 0.58 + 0.42 * sin(time * (2.4 + n * 0.7) + n * 1.9);
    float far = (q.x - centre) / (0.30 + 0.05 * drift);
    float height = (0.16 + level * 0.80) * beat * taper * exp(-far * far);
    float hill = smoothstep(height + 0.015, height * 0.30, abs(q.y)) * smoothstep(0.0, 0.06, height);
    waves += tint(i) * hill * (1.0 - waves * 0.42);

    vec2 cloud = vec2(centre * 1.1, 0.34 * sin(time * (0.7 + n * 0.21) + n * 1.3));
    vec2 away = q - cloud;
    mist += tint(i) * 0.024 / (dot(away, away) + 0.09);

    float turn = time * 3.4 + n * 1.5708;
    vec2 gap = q - vec2(cos(turn), sin(turn)) * (0.46 + 0.05 * sin(time * 2.0 + n));
    spin += tint(i) * 0.062 / (dot(gap, gap) + 0.055);
  }
  float line = exp(-abs(q.y) * 30.0) * taper;
  waves += vec3(0.85, 1.00, 0.97) * line * (0.25 + level * 0.55);
  vec3 light = mist * (0.7 + level * 0.5) + mix(waves, spin, work);

  float brightness = dot(light, vec3(0.30, 0.59, 0.11));
  // Colours that overlap turn grey; bring them back.
  light = max(vec3(0.0), mix(vec3(brightness), light, 1.7));
  light = mix(light, vec3(1.0, 0.20, 0.13) * (brightness * 1.1 + 0.10), alarm);
  light += vec3(0.55, 1.0, 0.90) * flash * (0.25 + 0.75 * depth);
  // Strong light fades to white instead of clipping.
  light = 1.0 - exp(-light * 1.45);

  // Dark glass, lit from the edge of the screen above it.
  vec3 glass = mix(vec3(0.012, 0.040, 0.048), vec3(0.060, 0.130, 0.140), q.y * 0.5 + 0.5);
  vec3 ball = glass + light * (0.30 + 0.70 * depth);
  float rim = pow(clamp(r / radius, 0.0, 1.0), 9.0);
  vec3 edge = mix(vec3(0.55, 0.95, 0.88), vec3(1.0, 0.80, 0.50), 0.5 - 0.5 * q.y);
  ball += mix(edge, vec3(1.0, 0.45, 0.35), alarm) * rim * (0.34 + 0.22 * q.y);
  vec2 shine = (p - vec2(0.0, radius * 0.60)) * vec2(1.45, 3.4) / radius;
  ball += vec3(0.95, 1.0, 1.0) * 0.30 * smoothstep(1.0, 0.0, length(shine));

  // A glow around the ball, stronger with the voice.
  float reach = max(0.0, r - radius);
  float glow = exp(-reach * 13.0) * smoothstep(1.0, 0.72, r) * (0.26 + level * 0.44 + flash * 0.5);
  vec3 around = mix(vec3(0.10, 0.78, 0.68), vec3(1.0, 0.62, 0.16), 0.5 + 0.5 * sin(angle * 2.0 + time * 0.9));
  around = mix(around, vec3(1.0, 0.25, 0.16), alarm);

  float cover = inside * 0.965;
  gl_FragColor = vec4(ball * cover + around * glow * (1.0 - inside), cover + glow * 0.62 * (1.0 - inside));
}`;

const UNIFORMS = ["size", "time", "level", "work", "alarm", "flash"];

/** Milliseconds between two pictures. A screen could show twice as many, which
    cost twice as much and look the same. */
const PAUSE = 30;

function build(canvas) {
  const gl = canvas.getContext("webgl", { alpha: true, antialias: false, powerPreference: "low-power" });
  if (!gl) {
    return null;
  }
  const program = gl.createProgram();
  for (const [kind, source] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, FRAGMENT],
  ]) {
    const shader = gl.createShader(kind);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    return null;
  }
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const corner = gl.getAttribLocation(program, "corner");
  gl.enableVertexAttribArray(corner);
  gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
  const places = Object.fromEntries(UNIFORMS.map((name) => [name, gl.getUniformLocation(program, name)]));
  return { gl, places };
}

export function createOrb(canvas) {
  let screen = build(canvas);
  // Without WebGL, a plain ball drawn by the style sheet stands in.
  canvas.classList.toggle("plain", !screen);
  canvas.addEventListener("webglcontextlost", (event) => {
    event.preventDefault();
    screen = null;
  });
  canvas.addEventListener("webglcontextrestored", () => {
    screen = build(canvas);
  });

  const now = { level: 0, work: 0, alarm: 0, flash: 0 };
  const goal = { level: 0, work: 0, alarm: 0, flash: 0 };
  let frame = 0;
  let last = 0;
  // Starts somewhere in the middle, where the lights are well spread.
  let time = 20;

  function draw(moment) {
    frame = requestAnimationFrame(draw);
    if (moment - last < PAUSE) {
      return;
    }
    const step = Math.min(0.05, (moment - last) / 1000);
    last = moment;
    // Loud sounds move it faster.
    time += step * (1 + now.level * 0.9);
    const approach = (name, speed) => {
      now[name] += (goal[name] - now[name]) * (1 - Math.exp(-step * speed));
    };
    approach("level", goal.level > now.level ? 26 : 7);
    approach("work", 10);
    approach("alarm", 12);
    approach("flash", goal.flash > now.flash ? 60 : 6);
    goal.flash = 0;
    canvas.style.setProperty("--level", now.level.toFixed(3));
    if (!screen) {
      return;
    }
    const pixels = Math.round(canvas.clientWidth * devicePixelRatio);
    if (pixels > 0 && canvas.width !== pixels) {
      canvas.width = pixels;
      canvas.height = pixels;
    }
    const { gl, places } = screen;
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.uniform2f(places.size, canvas.width, canvas.height);
    gl.uniform1f(places.time, time);
    for (const name of ["level", "work", "alarm", "flash"]) {
      gl.uniform1f(places[name], now[name]);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  return {
    /** Draws only between start and stop, so a hidden orb costs nothing. */
    start() {
      if (!frame) {
        last = 0;
        frame = requestAnimationFrame(draw);
      }
    },
    stop() {
      cancelAnimationFrame(frame);
      frame = 0;
      Object.assign(now, { level: 0, work: 0, alarm: 0, flash: 0 });
    },
    /** listening, working, done, problem or idle */
    setState(state) {
      goal.work = state === "working" ? 1 : 0;
      goal.alarm = state === "problem" ? 1 : 0;
      goal.flash = state === "done" ? 1 : 0;
      now.flash = Math.max(now.flash, goal.flash);
      if (state !== "listening") {
        goal.level = 0;
      }
    },
    setLevel(level) {
      goal.level = level;
    },
  };
}
