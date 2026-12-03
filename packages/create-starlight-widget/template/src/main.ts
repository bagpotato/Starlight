import { connect, SlError } from '@starlight/widget-sdk';
import css from './style.css?inline';

// style-src allows inline <style>; the shell only loads the entry module, so CSS ships inside it.
const style = document.createElement('style');
style.textContent = css;
document.head.append(style);

const root = document.querySelector<HTMLDivElement>('#root') ?? document.body.appendChild(document.createElement('div'));
root.id = 'root';

async function main() {
  const sl = await connect();
  sl.theme.apply();

  const title = document.createElement('h1');
  const counter = document.createElement('button');
  counter.type = 'button';
  root.append(title, counter);

  let clicks = (await sl.storage.get<number>('clicks')) ?? 0;
  const render = () => {
    title.textContent = String(sl.settings.current().greeting ?? 'Hola');
    counter.textContent = `Clicks: ${clicks}`;
    const { w, h } = sl.size.current();
    root.dataset.size = `${w}x${h}`;
  };
  counter.onclick = async () => {
    clicks += 1;
    render();
    await sl.storage.set('clicks', clicks);
  };
  sl.settings.onChange(render);
  sl.size.onResize(render);
  render();
}

main().catch((e: unknown) => {
  root.textContent = e instanceof SlError ? `Starlight: ${e.code}` : String(e);
});
