import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { Steps } from '../components/Sections';

mount(
  <Layout current="/como-funciona.html" next={{ href: '/demo.html', label: 'Pruébala en la demo' }}>
    <Steps />
  </Layout>,
);
