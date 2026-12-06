import React from 'react';
import { useTranslation } from 'react-i18next';
import type { ContentSummary, TranslationJob } from '../types';
import { Button } from './ui/Button';
import styles from './TranslationPanel.module.css';

const NO_JOBS: TranslationJob[] = [];

interface TranslationPanelProps {
  /** The language of source items */
  defaultLocale: string;
  /** The languages to translate into */
  locales: string[];
  /** The language of the item in the editor (the default language for a source item) */
  currentLocale: string;
  /** The translations of the source item (an unsaved item has none) */
  translations: ContentSummary[];
  /** The item in the editor is a translation whose source changed after it was translated */
  outdated?: boolean;
  /** The source of a translation is published (a translation is hidden otherwise) */
  sourcePublished?: boolean;
  /** The source text of a translation, shown beside the editor */
  sourceTitle?: string;
  sourceText?: string;
  loading?: boolean;
  /** The language being created (its button waits) */
  creating?: string | null;
  canCreate?: boolean;
  /** A translation provider is set: show the automatic translation */
  autoTranslate?: boolean;
  /** The automatic translations that are waiting or failed */
  jobs?: TranslationJob[];
  /** An automatic translation is being requested */
  requesting?: boolean;
  onOpenSource: () => void;
  onOpenTranslation: (id: string) => void;
  onCreate: (locale: string) => void;
  /** Translates the given languages automatically (all of them when omitted) */
  onAutoTranslate?: (locales?: string[]) => void;
}

/** Language switcher of the editor: one entry per language with its state, to open or to create */
export const TranslationPanel: React.FC<TranslationPanelProps> = ({
  defaultLocale,
  locales,
  currentLocale,
  translations,
  outdated = false,
  sourcePublished = true,
  sourceTitle,
  sourceText,
  loading = false,
  creating = null,
  canCreate = true,
  autoTranslate = false,
  jobs = NO_JOBS,
  requesting = false,
  onOpenSource,
  onOpenTranslation,
  onCreate,
  onAutoTranslate,
}) => {
  const { t } = useTranslation();
  const isTranslation = currentLocale !== '' && currentLocale !== defaultLocale;

  const stateLabel = (item: ContentSummary | undefined): string => {
    if (!item) return t('translations.stateMissing');
    if (item.status === 'published') return t('translations.statePublished');
    if (item.status === 'draft') return t('translations.stateDraft');
    return t('translations.stateOther');
  };

  return (
    <section className={styles.panel} aria-labelledby="translation-panel-title">
      <h2 id="translation-panel-title">{t('translations.title')}</h2>
      {loading ? (
        <p role="status" className={styles.note}>
          {t('translations.loading')}
        </p>
      ) : (
        <ul className={styles.list}>
          <li className={styles.item} aria-current={!isTranslation ? 'true' : undefined}>
            <strong lang={defaultLocale}>{defaultLocale}</strong>
            <span className={styles.state}>{t('translations.source')}</span>
            {isTranslation && (
              <Button variant="tool" onClick={onOpenSource}>
                {t('translations.openSource')}
              </Button>
            )}
          </li>
          {locales.map((locale) => {
            const item = translations.find((tr) => tr.locale === locale);
            const current = isTranslation && currentLocale === locale;
            const job = jobs.find((j) => j.locale === locale);
            return (
              <li key={locale} className={styles.item} aria-current={current ? 'true' : undefined}>
                <strong lang={locale}>{locale}</strong>
                <span
                  className={`${styles.state} ${item ? (styles[item.status] ?? '') : styles.missing}`}
                >
                  {stateLabel(item)}
                </span>
                {current && outdated && (
                  <span className={`${styles.state} ${styles.outdated}`}>
                    {t('translations.stateOutdated')}
                  </span>
                )}
                {job?.status === 'pending' && (
                  <span role="status" className={`${styles.state} ${styles.pending}`}>
                    {job.attempts > 0
                      ? t('translations.jobRetrying', { attempts: job.attempts + 1 })
                      : t('translations.jobPending')}
                  </span>
                )}
                {job?.status === 'failed' && (
                  <>
                    <span className={`${styles.state} ${styles.failed}`}>
                      {t('translations.jobFailed', { error: job.last_error ?? '' })}
                    </span>
                    {autoTranslate && canCreate && onAutoTranslate && (
                      <Button
                        variant="tool"
                        disabled={requesting}
                        aria-label={`${t('translations.jobRetry')} (${locale})`}
                        onClick={() => onAutoTranslate([locale])}
                      >
                        {t('translations.jobRetry')}
                      </Button>
                    )}
                  </>
                )}
                {item && !current && (
                  <Button
                    variant="tool"
                    aria-label={`${t('translations.open')} (${locale})`}
                    onClick={() => onOpenTranslation(item.id)}
                  >
                    {t('translations.open')}
                  </Button>
                )}
                {!item && canCreate && (
                  <Button
                    variant="tool"
                    disabled={creating !== null}
                    aria-label={`${t('translations.create')} (${locale})`}
                    onClick={() => onCreate(locale)}
                  >
                    {creating === locale ? t('translations.creating') : t('translations.create')}
                  </Button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {autoTranslate && canCreate && !isTranslation && onAutoTranslate && (
        <Button variant="tool" disabled={requesting || loading} onClick={() => onAutoTranslate()}>
          {requesting ? t('translations.autoRequesting') : t('translations.auto')}
        </Button>
      )}
      {isTranslation && (
        <>
          <p className={styles.note}>
            {t('translations.editingTranslation', { locale: currentLocale })}
          </p>
          {outdated && (
            <p className={`${styles.note} ${styles.warn}`}>{t('translations.outdatedNote')}</p>
          )}
          {!sourcePublished && (
            <p className={`${styles.note} ${styles.warn}`}>
              {t('translations.sourceNotPublished')}
            </p>
          )}
          {sourceText !== undefined && (
            <details className={styles.source} open={outdated}>
              <summary>{t('translations.showSource')}</summary>
              <p>
                <strong>{t('translations.sourceTitle')}:</strong> {sourceTitle}
              </p>
              <pre lang={defaultLocale}>{sourceText}</pre>
            </details>
          )}
        </>
      )}
    </section>
  );
};
