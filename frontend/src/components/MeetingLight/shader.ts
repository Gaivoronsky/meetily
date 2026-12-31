import { litPart, type LightState } from '@/lib/meetingLight';

const VERTEX = 'attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}';

/** Two streams of light, blue for the user and green for the others. `litPart` has to know how high `crest` can get. */
const FRAGMENT = `
precision highp float;
// Size of the whole light, of which the canvas can be only the lower part, a number for the grain, the way that the streams
// have gone, the pointer: its place and its strength
uniform vec2 R; uniform float T,P; uniform vec2 M;
uniform float left,right,split,rip,talk,alpha,day;
const vec3 YOU=vec3(.10,.50,.98),OTHERS=vec3(.16,.82,.56),BRIGHT=vec3(.78,.98,.72);
// The remainder: a recording takes hours, and the fraction of a large number is not exact
float hash(vec2 p){p=fract(mod(p,256.)*vec2(123.34,456.21));p+=dot(p,p+45.32);return fract(p.x*p.y);}
float noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);}
float fbm(vec2 p){float v=0.,a=.5;for(int i=0;i<4;i++){v+=a*noise(p);p=mat2(1.6,1.2,-1.2,1.6)*p+7.3;a*=.5;}return v;}
// How high one stream is here. who: -1 is the user, 1 are the others
float crest(float x,float who,float level){
  float slow=sin(x*1.9+P*.8*who+who)*.5+sin(x*3.1-P*.55+who*2.)*.28+(noise(vec2(x*1.5+who*9.,P*.4))-.5)*1.2;
  float braid=who*sin(x*2.3+P*.75)*split;
  float fine=(noise(vec2(x*8.-P*2.6*who,P*1.5+who*4.))-.5)*rip+(noise(vec2(x*13.+P*3.4*who,P*1.8))-.5)*rip*.22;
  float turn=.5+.5*sin(P*1.15);turn=who<0.?turn:1.-turn;
  float place=(who<0.?-.62:.62)+.12*sin(P*.4*who);
  float voice=talk*turn*exp(-pow((x-place)*1.9,2.))*(.75+.55*noise(vec2(P*7.,who*3.)));
  float bowl=.16*x*x;
  float pull=M.y*exp(-pow((x-M.x)*2.3,2.))*.5;
  return level*(1.+bowl+.2*slow+.42*braid+voice*.95+pull)+fine*.055*(.5+level*2.);
}
vec4 stream(vec2 q,float who,float level,vec3 tint){
  float h=crest(q.x,who,level),soft=.035+level*.30;
  float d=(q.y-h)/soft;
  vec2 w=vec2(fbm(q*1.3+vec2(P*.12*who,-P*.1)),fbm(q*1.3+vec2(4.7,P*.13)));
  float cloud=fbm(q*vec2(1.5,1.9)+w*1.7+who*3.);
  float body=1./(1.+exp(d*3.6));
  float depth=clamp((h-q.y)/max(h,.02),0.,1.);
  vec3 deep=mix(mix(tint*.42,tint*.55+vec3(.02,.03,.1),cloud),mix(pow(tint,vec3(1.25)),vec3(1.),.30),day);
  vec3 c=mix(deep,tint,smoothstep(.0,.62,depth+(cloud-.5)*.7));
  c=mix(c,mix(BRIGHT,vec3(1.),day*.35),smoothstep(.55,1.2,depth+(cloud-.42)*.85)*.72);
  // When it fills the window, it is deep and not bright: a text has to come out of it
  float full=smoothstep(.55,1.45,level);
  float down=smoothstep(.95,-.05,q.y+(cloud-.5)*.55);
  c=mix(c,mix(mix(tint*.36,mix(tint,BRIGHT,.18)*.74,down),mix(vec3(1.),tint,.16+.34*down),day),full*.88);
  float edge=(1.-full*.8)*exp(-d*d*2.6)*(.30+.45*noise(vec2(q.x*3.+P*who,P*.6)));
  c+=mix(tint,BRIGHT,.35)*edge*.75*(1.-day*.6);
  float a=body*(.42+.58*smoothstep(0.,.55,depth+(cloud-.5)*.5))+edge*.42;
  return vec4(c,clamp(a,0.,1.));
}
void main(){
  vec2 uv=gl_FragCoord.xy/R; vec2 q=vec2((uv.x-.5)*R.x/R.y*1.25,uv.y);
  vec4 a=stream(q,-1.,left,YOU),b=stream(q,1.,right,OTHERS);
  // Where both are, they add up: that is brighter than each of them
  vec3 night=1.-(1.-clamp(a.rgb,0.,1.)*a.a)*(1.-clamp(b.rgb,0.,1.)*b.a*.9);
  float cover=1.-(1.-a.a)*(1.-b.a);
  vec3 tone=(a.rgb*a.a+b.rgb*b.a)/max(a.a+b.a,.001);
  vec3 light=mix(tone,vec3(1.),.10)*cover;
  vec3 c=mix(night,light*.90,day); float o=cover*mix(.92,.90,day);
  float grain=(hash(gl_FragCoord.xy+T*61.)-.5)/180.;
  gl_FragColor=vec4(clamp(c+grain*o,0.,1.),o)*alpha;
}`;

const NUMBERS = ['T', 'P', 'left', 'right', 'split', 'rip', 'talk', 'alpha', 'day'] as const;

/** What is seen in one frame */
export interface Look extends LightState {
  /** The whole light in points of the canvas, which can be only the lower part of it */
  whole: { width: number; height: number };
  /** The way that the streams have gone */
  phase: number;
  /** 0 is the dark theme, 1 the light one */
  day: number;
  /** The light leans to the pointer: its place, as `placeAcross` has it, and how strongly */
  pointer: { x: number; pull: number };
}

export interface Brush {
  paint: (look: Look) => void;
  /** Gives the memory of the graphics card back */
  end: () => void;
}

/** From 0 to 1 across the whole light, which has this size, to the coordinate of the shader */
export const placeAcross = (part: number, width: number, height: number) => (part - 0.5) * (width / height) * 1.25;

/** Null if there is no WebGL, or if it cannot draw this */
export function makeBrush(canvas: HTMLCanvasElement): Brush | null {
  const gl = canvas.getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: false });
  const program = gl?.createProgram();
  if (!gl || !program) return null;
  const add = (type: number, text: string) => {
    const shader = gl.createShader(type);
    if (!shader) return;
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  };
  add(gl.VERTEX_SHADER, VERTEX);
  add(gl.FRAGMENT_SHADER, FRAGMENT);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    console.warn('The light is a plain gradient, WebGL cannot draw it:', gl.getProgramInfoLog(program));
    return null;
  }
  gl.useProgram(program);
  // One triangle that is larger than the canvas
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const corner = gl.getAttribLocation(program, 'p');
  gl.enableVertexAttribArray(corner);
  gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
  const place = (name: string) => gl.getUniformLocation(program, name);
  const [size, pointerPlace, numbers] = [place('R'), place('M'), NUMBERS.map((name) => [name, place(name)] as const)];

  return {
    paint({ whole, phase, day, pointer, kick, ...look }) {
      const { width, height } = canvas;
      gl.viewport(0, 0, width, height);
      gl.disable(gl.SCISSOR_TEST);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      if (!look.alpha) return;
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(0, 0, width, Math.ceil(whole.height * litPart({ ...look, kick })));
      const values = { ...look, left: look.left + kick, right: look.right + kick, T: Math.random(), P: phase, day };
      gl.uniform2f(size, whole.width, whole.height);
      gl.uniform2f(pointerPlace, pointer.x, pointer.pull);
      for (const [name, at] of numbers) gl.uniform1f(at, values[name]);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    end: () => gl.getExtension('WEBGL_lose_context')?.loseContext(),
  };
}
