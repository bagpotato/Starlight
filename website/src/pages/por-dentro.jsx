import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { Inside } from '../components/Sections';

mount(
  <Layout current="/por-dentro.html" next={{ href: '/descargar.html', label: 'Descargar Starlight' }}>
    <Inside />
  </Layout>,
);
