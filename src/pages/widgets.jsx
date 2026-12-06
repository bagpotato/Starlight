import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { Widgets } from '../components/Sections';

mount(
  <Layout current="/widgets.html" next={{ href: '/por-dentro.html', label: 'Under the hood' }}>
    <Widgets />
  </Layout>,
);
