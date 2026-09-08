import { describe, expect, it } from 'vitest';
import { UpdateGlobalConfigRequest, UserConfigOverrideRequest } from './admin.js';
import { EffectiveManagedConfig } from './config.js';

describe('admin speaker inheritance patch contract', () => {
  it.each([UpdateGlobalConfigRequest, UserConfigOverrideRequest])(
    'accepts source clear without widening other fields',
    (schema) => {
      expect(schema.parse({ speakerIdentitySource: null }).speakerIdentitySource).toBeNull();
      expect(schema.parse({}).speakerIdentitySource).toBeUndefined();
      expect(schema.safeParse({ speakerIdentitySource: 'pyannote' }).success).toBe(false);
      expect(schema.safeParse({ maxSpeakers: null }).success).toBe(false);
    }
  );
  it('never admits null into the effective recording source', () => {
    expect(EffectiveManagedConfig.shape.speakerIdentitySource.safeParse(null).success).toBe(false);
    expect(EffectiveManagedConfig.shape.speakerIdentitySource.parse(undefined)).toBe('local');
  });
});
