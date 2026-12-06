import { useEffect, useState } from 'react';
import { aegisApi } from '../api/client';
import type { I18nInfo } from '../types';

/** The languages of the site, or null while loading or when `[i18n]` is off */
export const useI18nInfo = (): I18nInfo | null => {
  const [info, setInfo] = useState<I18nInfo | null>(null);
  useEffect(() => {
    let cancelled = false;
    aegisApi
      .getI18nInfo()
      .then((loaded) => {
        if (!cancelled) setInfo(loaded.enabled ? loaded : null);
      })
      .catch(() => {
        if (!cancelled) setInfo(null);
      });
    return () => {
      cancelled = true;
    };
  }, []);
  return info;
};
