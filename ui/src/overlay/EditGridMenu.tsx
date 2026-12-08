import { DEFAULT_EDIT_GRID } from '../grid/editGridConfig';
import { EditGridPopover } from '../base/EditGridPopover';
import { useStarlightStore } from '../store/useStarlightStore';
import { recordPanelOrigin } from '../theme/motionHooks';

/**
 * Edit-mode "Cuadrícula" menu. It lives in the overlay layer because web tiles are
 * native views painted above base: a menu drawn in base ends up behind the cards.
 */
export function EditGridMenu() {
  const open = useStarlightStore((s) => s.activeOverlay === 'editGrid');
  const anchor = useStarlightStore((s) => s.editGridAnchor);
  const settings = useStarlightStore((s) => s.settings);
  const accent = useStarlightStore(
    (s) => s.spaces.find((space) => space.id === s.activeSpaceId)?.accent,
  );
  const updateSettings = useStarlightStore((s) => s.updateSettings);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);

  if (!anchor) return null;
  // Origin of the button-to-panel animation (consumed when the popover opens).
  if (open) recordPanelOrigin('editGrid', anchor);

  return (
    <div style={{ position: 'fixed', ...anchor, pointerEvents: 'none' }}>
      <EditGridPopover
        open={open}
        config={{
          editGridStyle: settings.editGridStyle,
          editGridDotSize: settings.editGridDotSize,
          editGridOpacity: settings.editGridOpacity,
          editGridColor: settings.editGridColor,
          editGridWave: settings.editGridWave,
        }}
        accentColor={accent || settings.accent}
        onChange={updateSettings}
        onReset={() => updateSettings({ ...DEFAULT_EDIT_GRID })}
        onClose={() => setActiveOverlay(null)}
      />
    </div>
  );
}
