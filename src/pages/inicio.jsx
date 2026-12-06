import { mount } from '../mount';
import { Layout } from '../components/Layout';
import { Hero } from '../components/Hero';
import { GardenShowcase } from '../components/GardenShowcase';

mount(
  <Layout current="/" next={{ href: '/como-funciona.html', label: 'How it works' }}>
    {({
      openDownload,
      gardenId,
      gardenPaused,
      onSelectGarden,
      onNextGarden,
      onToggleGardenPaused,
    }) => (
      <>
        <Hero
          onOpenDownload={openDownload}
          gardenId={gardenId}
          gardenPaused={gardenPaused}
          onNextGarden={onNextGarden}
          onToggleGardenPaused={onToggleGardenPaused}
        />
        <GardenShowcase activeGardenId={gardenId} onSelectGarden={onSelectGarden} />
      </>
    )}
  </Layout>,
);
