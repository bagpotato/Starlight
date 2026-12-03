import { Download } from 'lucide-react';
import { BrandMark } from './BrandMark';

const STEPS = [
  {
    title: 'Entra en modo edición',
    text: 'Aparecen las celdas de la cuadrícula bajo tus tarjetas. Nada se mueve hasta que tú lo muevas.',
    keys: ['Editar'],
  },
  {
    title: 'Arrastra por el asa ⠿',
    text: 'La tarjeta se desplaza con la página viva dentro, sin capturas. Las vecinas se apartan para dejarle sitio.',
    keys: ['Espacio', '← ↑ → ↓'],
  },
  {
    title: 'Estira desde la esquina',
    text: 'El tamaño salta de celda en celda, así que todo queda alineado sin que tengas que apuntar.',
    keys: ['Mayús', '← ↑ → ↓'],
  },
  {
    title: 'Sal y sigue navegando',
    text: 'La distribución se guarda en el espacio actual. Al volver mañana, cada tarjeta está donde la dejaste.',
    keys: ['Esc'],
  },
];

export function Steps() {
  return (
    <section id="como-funciona" className="section">
      <div className="wrap">
        <h1 className="h2">Ordenar la web es arrastrar tarjetas.</h1>
        <p className="lead">
          En lugar de una fila de pestañas que no para de crecer, cada página ocupa un hueco de la
          cuadrícula. Reorganizarlas lleva cuatro gestos, con ratón o solo con teclado.
        </p>

        <ol className="steps">
          {STEPS.map((s) => (
            <li key={s.title} className="step">
              <h3 className="step-title">{s.title}</h3>
              <p className="step-text">{s.text}</p>
              <p className="step-keys">
                {s.keys.map((k) => (
                  <kbd key={k}>{k}</kbd>
                ))}
              </p>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}

const WIDGETS = [
  { name: 'Tiempo', does: 'Temperatura actual y previsión por horas.', asks: 'Internet (Open-Meteo). Ubicación, solo si la das.' },
  { name: 'Música', does: 'Pausa o silencia cualquier tarjeta que esté sonando, sin cambiar de espacio.', asks: 'Ver qué tarjetas reproducen audio.' },
  { name: 'Monitor', does: 'Memoria en uso, tarjetas activas y cuáles están en reposo.', asks: 'Nada. Funciona solo en tu equipo.' },
  { name: 'Descargas', does: 'Progreso en vivo y acceso directo a lo último que bajaste.', asks: 'Tu lista de descargas.' },
  { name: 'Marcadores', does: 'Tus carpetas de marcadores, listas para abrir como tarjeta.', asks: 'Almacenamiento local.' },
  { name: 'Calendario', does: 'Vista mensual y recordatorios guardados en tu equipo.', asks: 'Nada. Sin cuentas externas.' },
  { name: 'RSS', does: 'Tus blogs y medios en orden cronológico, sin algoritmo.', asks: 'Internet, solo a las fuentes que añadas.' },
  { name: 'Portapapeles', does: 'Fragmentos y enlaces que decides guardar.', asks: 'Almacenamiento local.' },
  { name: 'Buscador', does: 'Una caja de búsqueda que abre los resultados como tarjeta nueva.', asks: 'Abrir direcciones.' },
];

export function Widgets() {
  return (
    <section id="widgets" className="section section--cells">
      <div className="wrap">
        <h1 className="h2">Nueve widgets de serie, cada uno con permisos a la vista.</h1>
        <p className="lead">
          Los widgets ocupan la cuadrícula igual que una página. Cada uno corre aislado y solo
          accede a lo que pide aquí. Con el SDK puedes crear los tuyos e instalar los de otros.
        </p>

        <div className="catalog" role="table" aria-label="Widgets incluidos">
          <div className="catalog-row catalog-row--head" role="row">
            <span role="columnheader">Widget</span>
            <span role="columnheader">Qué hace</span>
            <span role="columnheader">Qué necesita</span>
          </div>
          {WIDGETS.map((w) => (
            <div key={w.name} className="catalog-row" role="row">
              <span role="cell" className="catalog-name">
                {w.name}
              </span>
              <span role="cell">{w.does}</span>
              <span role="cell" className="catalog-asks">
                {w.asks}
              </span>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

const INSIDE = [
  {
    term: 'Motor',
    text: 'Usa el WebView2 de Edge que ya trae Windows, y Windows lo mantiene al día. Por eso el instalador ronda los 10 MB.',
  },
  {
    term: 'Esquinas redondeadas de verdad',
    text: 'Cada página se recorta en la GPU con DirectComposition, también mientras la arrastras o la estiras.',
  },
  {
    term: 'Tus datos',
    text: 'Historial, marcadores y sesiones se guardan en una base de datos local. No hay cuentas obligatorias ni telemetría.',
  },
  {
    term: 'Anuncios y rastreadores',
    text: 'Bloqueador integrado con las listas EasyList y EasyPrivacy, sin instalar nada más.',
  },
  {
    term: 'Espacios privados',
    text: 'Un perfil InPrivate aislado: sin historial, sin caché y sin extensiones. Al cerrarlo se borra entero.',
  },
  {
    term: 'Actualizaciones',
    text: 'Firmadas y verificadas antes de instalarse. Si una versión no arranca, Starlight vuelve sola a la anterior.',
  },
  {
    term: 'Cambiar de navegador',
    text: 'Importa marcadores e historial de Chrome, Edge y Firefox. Las contraseñas, cookies y tarjetas no se tocan.',
  },
];

export function Inside() {
  return (
    <section id="por-dentro" className="section">
      <div className="wrap inside">
        <div className="inside-head">
          <h1 className="h2">Por dentro, hecho para Windows.</h1>
          <p className="lead">
            Starlight está escrito en Rust sobre las APIs nativas de Windows 11: fondo Mica, Snap
            Layouts y Narrador funcionan como en cualquier app del sistema.
          </p>
        </div>
        <dl className="inside-list">
          {INSIDE.map((item) => (
            <div key={item.term} className="inside-item">
              <dt>{item.term}</dt>
              <dd>{item.text}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}

export function DownloadBand({ onOpenDownload }) {
  return (
    <section className="band" aria-labelledby="band-title">
      <div className="wrap band-inner">
        <img
          className="band-star band-star--light"
          src="/brand/starlight-3d-light.png"
          alt=""
          width="220"
          height="220"
          loading="lazy"
        />
        <img
          className="band-star band-star--dark"
          src="/brand/starlight-3d-dark.png"
          alt=""
          width="220"
          height="220"
          loading="lazy"
        />
        <div>
          <h1 id="band-title" className="h2">
            Monta tu primera cuadrícula hoy.
          </h1>
          <p className="lead">
            Se instala sin permisos de administrador y se desinstala desde Configuración, como
            cualquier app.
          </p>
          <button type="button" className="btn btn--primary btn--large" onClick={onOpenDownload}>
            <Download size={20} aria-hidden="true" />
            Descargar Starlight 0.1.0
          </button>
        </div>
      </div>
    </section>
  );
}

export function Footer() {
  return (
    <footer className="footer">
      <div className="wrap footer-inner">
        <span className="footer-brand">
          <BrandMark size={18} />
          Starlight
        </span>
        <span>Un navegador para Windows donde la cuadrícula es el cielo.</span>
        <a href="#top">Volver arriba</a>
      </div>
    </footer>
  );
}
