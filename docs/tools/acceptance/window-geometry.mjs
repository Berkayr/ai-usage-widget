import assert from 'node:assert/strict';
import {isDeepStrictEqual} from 'node:util';
import {setTimeout as delay} from 'node:timers/promises';

export async function waitForGeometry(read, check, {timeout = 2000, interval = 100} = {}) {
  const deadline = performance.now() + timeout;
  let previous, failure;
  while (performance.now() < deadline) {
    let sample;
    try {
      sample = await read(Math.max(1, Math.ceil(deadline - performance.now())));
    } catch (error) {
      if (error.name !== 'TimeoutError') throw error;
      throw failure ?? error;
    }
    try {
      check(sample);
      if (previous && isDeepStrictEqual(previous.native, sample.native)) return sample;
      previous = sample;
      failure = Error('Native window geometry did not stabilize');
    } catch (error) {
      if (error.code !== 'ERR_ASSERTION') throw error;
      previous = undefined;
      failure = error;
    }
    const remaining = deadline - performance.now();
    if (remaining > 0) await delay(Math.min(interval, remaining));
  }
  throw failure ?? Error('Timed out waiting for native window geometry');
}

export function checkGeometry(name, {native,dom}, {rightInset, previousWidth} = {}) {
  assert.equal(dom.shape, name.split('-')[0]);
  assert(Math.abs(native.inner.width/native.dpi-dom.width)<3, `Native width disagrees with DOM viewport: ${name} ${native.inner.width}/${native.dpi} vs ${dom.width}`);
  assert(Math.abs(native.inner.height/native.dpi-dom.height)<3, `Native height disagrees with DOM viewport: ${name} ${native.inner.height}/${native.dpi} vs ${dom.height}`);
  assert(dom.marks>0,'Fictional quota marks missing; empty-window geometry is insufficient');
  if(['circle','square'].includes(dom.shape)) assert(Math.abs(native.inner.width-native.inner.height)<=3,`Fixed shape native window is not square: ${native.inner.width}x${native.inner.height}`);
  assert(!dom.overflow,'Native provider cards clipped');
  assert(dom.shell.right<=dom.width+1 && dom.shell.bottom<=dom.height+1,`Widget outside real window: ${name} shell ${dom.shell.right}x${dom.shell.bottom} in ${dom.width}x${dom.height}`);
  assert(native.size.width>0 && native.size.height>0,'Missing outer window size');
  const {x,y} = native.position;
  const {width,height} = native.size;
  const right = dom.screen.width*native.dpi, bottom = dom.screen.height*native.dpi;
  assert(x>=-1 && y>=-1,`Widget outside screen origin: ${name} at ${x},${y}`);
  assert(x+width<=right+3,`Outer window exceeds screen width: ${name} ${x}+${width} > ${right}+3`);
  assert(y+height<=bottom+3,`Outer window exceeds screen height: ${name} ${y}+${height} > ${bottom}+3`);
  if (rightInset !== undefined) {
    assert(Math.abs(right-x-width-rightInset*native.dpi)<=3,`Right inset changed after resize: ${name} at ${x} with width ${width}, expected ${rightInset} CSS px inset`);
  }
  if (previousWidth !== undefined) {
    assert(width>previousWidth,`Portrait Medium must be wider than Small: ${width} <= ${previousWidth}`);
  }
}
