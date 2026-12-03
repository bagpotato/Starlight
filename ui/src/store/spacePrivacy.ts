/**
 * Privacy boundary between spaces (audit A10): a card may never cross from a
 * private (InPrivate) space into a normal one, nor the other way round, nor
 * between two different private profiles. Its URL would otherwise reach
 * `store.saveState` / exports, or a normal-profile page would be reopened with
 * the private session (and vice versa). Same rule as the link context menu.
 */
import type { Profile, Space, SpaceId } from '../types/model';

export const PRIVATE_MOVE_BLOCKED_MESSAGE =
  'Las tarjetas no pueden moverse entre espacios privados y normales';

type ProfilesLike = ReadonlyArray<Pick<Profile, 'id' | 'private'>>;
type SpacesLike = ReadonlyArray<Pick<Space, 'id' | 'profileId'>>;

function isPrivateProfile(profiles: ProfilesLike, profileId: string | undefined): boolean {
  return Boolean(profileId && profiles.find((p) => p.id === profileId)?.private);
}

/**
 * Whether a card living in `fromSpaceId` may be moved to `toSpaceId`.
 * Moves between two normal profiles are allowed; any move that involves a
 * private space is allowed only inside that very profile.
 */
export function canMoveBetweenSpaces(
  profiles: ProfilesLike,
  spaces: SpacesLike,
  fromSpaceId: SpaceId | null | undefined,
  toSpaceId: SpaceId,
): boolean {
  const to = spaces.find((s) => s.id === toSpaceId);
  if (!to) return false;
  const from = fromSpaceId ? spaces.find((s) => s.id === fromSpaceId) : undefined;
  // A card without an owner space cannot leak anything from a private one.
  if (!from) return true;
  if (from.profileId === to.profileId) return true;
  return !isPrivateProfile(profiles, from.profileId) && !isPrivateProfile(profiles, to.profileId);
}

/** Spaces (other than `fromSpaceId`) a card of `fromSpaceId` may be sent to. */
export function moveTargetSpaces<T extends Pick<Space, 'id' | 'profileId'>>(
  profiles: ProfilesLike,
  spaces: readonly T[],
  fromSpaceId: SpaceId | null | undefined,
): T[] {
  return spaces.filter((s) => s.id !== fromSpaceId && canMoveBetweenSpaces(profiles, spaces, fromSpaceId, s.id));
}
