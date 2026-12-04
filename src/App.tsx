import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  CheckCircle2,
  Cpu,
  Disc,
  Download,
  FileWarning,
  FolderCheck,
  FolderOpen,
  Gamepad2,
  HardDrive,
  Library,
  Play,
  PlusCircle,
  RefreshCw,
  Settings as SettingsIcon,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Upload,
} from 'lucide-react';
import {
  buildOrRunLaunchCommand,
  downloadRealCatalogGame,
  fetchEmbeddedBiosStatus,
  fetchEmulatorsStatus,
  fetchHardwareCapabilities,
  fetchInstalledGamePaths,
  fetchLauncherUpdateStatus,
  INITIAL_CATALOG_GAMES,
  inspectUploadedFileInBrowser,
  installEmulatorCoreOnDesktop,
  isTauriDesktop,
  LAUNCHER_VERSION,
  pickAndAuditLocalGameOnDesktop,
  pickAndInstallBiosOnDesktop,
  triggerLauncherSelfUpdate,
} from './bridge/launcherBridge';
import { useGamepadNavigation } from './hooks/useGamepad';
import type {
  BiosStatusEntry,
  CatalogGameEntry,
  ConsoleGen,
  EmulatorInstallStatus,
  GraphicsPreset,
  HardwareCapabilities,
  LaunchCommandSpec,
  SecurityAuditReport,
  UpdateCheckInfo,
} from './types/launcher';

type ActiveTab = 'library' | 'store' | 'bios' | 'settings';

export function App() {
  const [activeTab, setActiveTab] = useState<ActiveTab>('library');
  const [genFilter, setGenFilter] = useState<'ALL' | ConsoleGen>('ALL');
  const [games, setGames] = useState<CatalogGameEntry[]>(INITIAL_CATALOG_GAMES);
  const [selectedGameId, setSelectedGameId] = useState<string>(INITIAL_CATALOG_GAMES[0].id);

  const [preset, setPreset] = useState<GraphicsPreset>('Ultra4k');
  const [portableMode, setPortableMode] = useState<boolean>(true);
  const [customDirectUrl, setCustomDirectUrl] = useState<string>('');

  const [hardware, setHardware] = useState<HardwareCapabilities | null>(null);
  const [biosList, setBiosList] = useState<BiosStatusEntry[]>([]);
  const [emulatorsStatus, setEmulatorsStatus] = useState<EmulatorInstallStatus[]>([]);
  const [installingEmu, setInstallingEmu] = useState<ConsoleGen | null>(null);

  const [updateInfo, setUpdateInfo] = useState<UpdateCheckInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState<boolean>(false);
  const [installingUpdate, setInstallingUpdate] = useState<boolean>(false);

  const [busyBanner, setBusyBanner] = useState<string | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);
  const [lastLaunchSpec, setLastLaunchSpec] = useState<LaunchCommandSpec | null>(null);
  const [auditReport, setAuditReport] = useState<SecurityAuditReport | null>(null);

  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const runUpdateCheck = useCallback(async (manual = false) => {
    if (manual) setCheckingUpdate(true);
    try {
      const info = await fetchLauncherUpdateStatus();
      setUpdateInfo(info);
    } catch {
      // Silently ignore offline errors during background startup check
    } finally {
      if (manual) setCheckingUpdate(false);
    }
  }, []);

  const handleInstallNewRelease = async () => {
    if (!updateInfo) return;
    const url = updateInfo.installer_download_url || updateInfo.release_page_url;
    setInstallingUpdate(true);
    setBusyBanner(
      `جاري تحميل الإصدار الجديد (v${updateInfo.latest_version}) وتشغيل المثبت تلقائياً...`
    );
    try {
      await triggerLauncherSelfUpdate(url);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
      setInstallingUpdate(false);
      setBusyBanner(null);
    }
  };

  useEffect(() => {
    fetchHardwareCapabilities().then((hw) => {
      setHardware(hw);
      setPreset(hw.recommended_preset);
    });
    fetchEmbeddedBiosStatus().then(setBiosList);
    fetchEmulatorsStatus().then(setEmulatorsStatus);
    fetchInstalledGamePaths().then((savedMap) => {
      if (Object.keys(savedMap).length > 0) {
        setGames((prev) =>
          prev.map((g) =>
            savedMap[g.id]
              ? { ...g, installed: true, real_file_path: savedMap[g.id] }
              : g
          )
        );
      }
    });
    runUpdateCheck(false);
    const timer = window.setInterval(() => runUpdateCheck(false), 10 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [runUpdateCheck]);

  const visibleGames = useMemo(
    () => games.filter((g) => genFilter === 'ALL' || g.console === genFilter),
    [games, genFilter]
  );

  const selectedGame = useMemo(
    () =>
      visibleGames.find((g) => g.id === selectedGameId) ??
      visibleGames[0] ??
      games[0],
    [visibleGames, games, selectedGameId]
  );

  const selectPrevGame = useCallback(() => {
    if (visibleGames.length === 0) return;
    const idx = visibleGames.findIndex((g) => g.id === selectedGame.id);
    const prevIdx = (idx - 1 + visibleGames.length) % visibleGames.length;
    setSelectedGameId(visibleGames[prevIdx].id);
  }, [visibleGames, selectedGame]);

  const selectNextGame = useCallback(() => {
    if (visibleGames.length === 0) return;
    const idx = visibleGames.findIndex((g) => g.id === selectedGame.id);
    const nextIdx = (idx + 1) % visibleGames.length;
    setSelectedGameId(visibleGames[nextIdx].id);
  }, [visibleGames, selectedGame]);

  // Real 1-Click Play Handler:
  // - If Homebrew game isn't downloaded yet -> downloads via 5-Layer Shield -> auto-installs Emulator -> launches!
  // - If Verified Disc Profile (like Spy vs. Spy SLES-53078) isn't linked yet -> opens native File Picker -> audits -> launches!
  // - If already installed -> auto-installs Emulator if needed -> launches real game immediately!
  const handlePlayNow = useCallback(
    async (game: CatalogGameEntry) => {
      setErrorBanner(null);
      setLastLaunchSpec(null);

      try {
        let readyGame = game;

        if (!readyGame.installed || !readyGame.real_file_path) {
          if (readyGame.source_kind === 'homebrew_direct' && readyGame.download_url) {
            setBusyBanner(
              `جاري تحميل "${readyGame.title_ar}" وفحصها عبر درع الحماية الخماسي وتجهيز المحاكي...`
            );
            const dlOutcome = await downloadRealCatalogGame(readyGame);
            setAuditReport(dlOutcome.audit_report);

            if (!dlOutcome.audit_report.safe_to_install || !dlOutcome.promoted_game_path) {
              setBusyBanner(null);
              setErrorBanner(dlOutcome.audit_report.summary_ar);
              return;
            }

            readyGame = {
              ...readyGame,
              installed: true,
              real_file_path: dlOutcome.promoted_game_path,
            };
            setGames((prev) =>
              prev.map((item) => (item.id === readyGame.id ? readyGame : item))
            );
          } else if (isTauriDesktop()) {
            setBusyBanner(
              `اختر ملف القرص الأصلي (.iso / .chd) للعبة "${readyGame.title_ar}" لفحصه أمنياً وتشغيله فوراً...`
            );
            const imported = await pickAndAuditLocalGameOnDesktop(
              readyGame.id,
              readyGame.console
            );
            setAuditReport(imported.audit_report);

            if (!imported.audit_report.safe_to_install) {
              setBusyBanner(null);
              setErrorBanner(imported.audit_report.summary_ar);
              return;
            }

            readyGame = {
              ...readyGame,
              installed: true,
              real_file_path: imported.chosen_path,
            };
            setGames((prev) =>
              prev.map((item) => (item.id === readyGame.id ? readyGame : item))
            );
          } else {
            // In web preview mode, trigger file input to inspect real file or demonstrate Spy vs. Spy audit
            fileInputRef.current?.click();
            return;
          }
        }

        setBusyBanner(
          `جاري التحقق من محاكي ${readyGame.console} (يُحمّل تلقائياً عند أول مرة) وإقلاع "${readyGame.title_ar}" بملء الشاشة...`
        );
        const spec = await buildOrRunLaunchCommand(readyGame.console, readyGame, preset);
        setLastLaunchSpec(spec);
        fetchEmulatorsStatus().then(setEmulatorsStatus);
        setBusyBanner(null);
      } catch (err) {
        setBusyBanner(null);
        setErrorBanner(err instanceof Error ? err.message : String(err));
      }
    },
    [preset]
  );

  const handleImportNewCustomGame = async (consoleGen: ConsoleGen) => {
    setErrorBanner(null);
    if (!isTauriDesktop()) {
      fileInputRef.current?.click();
      return;
    }
    try {
      setBusyBanner('اختر ملف اللعبة (.iso / .chd / .bin / .pkg) لفحصه عبر الطبقات الخمس...');
      const customId = `custom-${Date.now()}`;
      const outcome = await pickAndAuditLocalGameOnDesktop(customId, consoleGen);
      setAuditReport(outcome.audit_report);
      setBusyBanner(null);

      if (!outcome.audit_report.safe_to_install) {
        setErrorBanner(outcome.audit_report.summary_ar);
        return;
      }

      const detectedSerial = outcome.audit_report.extracted_serial || 'CUSTOM-DISC';
      const detectedTitle =
        outcome.audit_report.matched_official_title ||
        outcome.audit_report.file_name.replace(/\.[^.]+$/, '');

      // If user picked Spy vs. Spy SLES-53078 via generic import, link it straight to the Spy vs. Spy card!
      if (detectedSerial === 'SLES-53078') {
        setGames((prev) =>
          prev.map((g) =>
            g.id === 'spy-vs-spy-ps2'
              ? { ...g, installed: true, real_file_path: outcome.chosen_path }
              : g
          )
        );
        setSelectedGameId('spy-vs-spy-ps2');
        setActiveTab('library');
        return;
      }

      const newEntry: CatalogGameEntry = {
        id: customId,
        serial_id: detectedSerial,
        title_ar: detectedTitle,
        title_en: outcome.audit_report.file_name,
        description_ar: 'لعبة مستوردة محلياً اجتازت جميع طبقات الفحص الجنائي الخمس بنجاح.',
        console: consoleGen,
        size_bytes: 0,
        size_label: 'قرص مفحوص محلياً ✓',
        container_ext: outcome.chosen_path.split('.').pop() || 'iso',
        sha256: outcome.audit_report.computed_sha256 || '',
        download_url: '',
        source_kind: 'user_imported',
        cover_image:
          consoleGen === 'PS2'
            ? '/artworks/ps2_stadium_night.jpg'
            : consoleGen === 'PS3'
              ? '/artworks/ps3_highway_drift.jpg'
              : consoleGen === 'PS4'
                ? '/artworks/ps4_desert_legends.jpg'
                : '/artworks/ps1_crystal_oasis.jpg',
        release_year: 2005,
        genre_ar: `مكتبة ${consoleGen} المفحوصة`,
        installed: true,
        real_file_path: outcome.chosen_path,
        playtime_hours: 0,
        target_fps: '60 FPS • مفحوصة أمنياً',
      };

      setGames((prev) => [newEntry, ...prev]);
      setSelectedGameId(newEntry.id);
      setActiveTab('library');
    } catch (err) {
      setBusyBanner(null);
      setErrorBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDownloadFromCustomUrl = async () => {
    if (!customDirectUrl.trim().startsWith('https://')) {
      setErrorBanner('يرجى إدخال رابط مباشر يبدأ بـ https:// لتحميل ملف اللعبة وفحصه في الحجر الصحي.');
      return;
    }
    setErrorBanner(null);
    const urlLower = customDirectUrl.trim().toLowerCase();
    const ext = urlLower.endsWith('.chd')
      ? 'chd'
      : urlLower.endsWith('.pkg')
        ? 'pkg'
        : urlLower.endsWith('.bin')
          ? 'bin'
          : 'iso';

    // Link directly to Spy vs. Spy if URL looks like spy vs spy or SLES-53078, otherwise add to PS2 library
    const targetSpy =
      urlLower.includes('spy') || urlLower.includes('53078') || selectedGame?.id === 'spy-vs-spy-ps2';

    const tempEntry: CatalogGameEntry = targetSpy
      ? {
          ...games[0],
          container_ext: ext,
          download_url: customDirectUrl.trim(),
          sha256: '',
        }
      : {
          id: `cloud-${Date.now()}`,
          serial_id: 'CLOUD-HTTPS',
          title_ar: customDirectUrl.split('/').pop() || 'لعبة سحابية مفحوصة',
          title_en: 'Verified Cloud Backup',
          description_ar: 'تم تحميلها عبر HTTPS وفحصها داخل الحجر الصحي الخماسي.',
          console: 'PS2',
          size_bytes: 0,
          size_label: 'سحابة HTTPS',
          container_ext: ext,
          sha256: '',
          download_url: customDirectUrl.trim(),
          source_kind: 'user_imported',
          cover_image: '/artworks/ps2_spy_vs_spy.jpg',
          release_year: 2005,
          genre_ar: 'مكتبة سحابية مفحوصة',
          installed: false,
          playtime_hours: 0,
          target_fps: '60 FPS • مفحوصة أمنياً',
        };

    try {
      setBusyBanner('جاري التحميل المعزول داخل الحجر الصحي وفحص الطبقات الخمس...');
      const out = await downloadRealCatalogGame(tempEntry);
      setAuditReport(out.audit_report);
      setBusyBanner(null);

      if (!out.audit_report.safe_to_install || !out.promoted_game_path) {
        setErrorBanner(out.audit_report.summary_ar);
        return;
      }

      if (targetSpy) {
        setGames((prev) =>
          prev.map((g) =>
            g.id === 'spy-vs-spy-ps2'
              ? { ...g, installed: true, real_file_path: out.promoted_game_path! }
              : g
          )
        );
        setSelectedGameId('spy-vs-spy-ps2');
      } else {
        const installedEntry = {
          ...tempEntry,
          installed: true,
          real_file_path: out.promoted_game_path,
        };
        setGames((prev) => [installedEntry, ...prev]);
        setSelectedGameId(installedEntry.id);
      }
      setCustomDirectUrl('');
    } catch (err) {
      setBusyBanner(null);
      setErrorBanner(err instanceof Error ? err.message : String(err));
    }
  };

  // Interactive test demonstrating the forensic audit of Spy vs. Spy [SLES-53078] ISO vs Malware
  const handleVerifySpyVsSpyDemo = () => {
    const isoBytes = new Uint8Array(0x9000);
    // Write genuine ISO9660 "CD001" signature at 0x8001 + PS2 SYSTEM.CNF (`BOOT2 = cdrom0:\SLES_530.78;1`)
    isoBytes.set([0x43, 0x44, 0x30, 0x30, 0x31], 0x8001);
    const sysCnf = new TextEncoder().encode(
      'BOOT2 = cdrom0:\\SLES_530.78;1\r\nVER = 1.01\r\nVMODE = PAL\r\n'
    );
    isoBytes.set(sysCnf, 0x8800);
    const cleanSpyFile = new File([isoBytes], 'Spy vs. Spy (Europe) [SLES-53078].iso', {
      type: 'application/octet-stream',
    });
    inspectUploadedFileInBrowser(cleanSpyFile).then(setAuditReport);
  };

  const handleSimulateMalwareTest = () => {
    const mzHeaderBytes = new Uint8Array([
      0x4d, 0x5a, 0x90, 0x00, 0x03, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00,
    ]);
    const fakeIsoFile = new File([mzHeaderBytes], 'Spy_vs_Spy_Infected_Crack.iso', {
      type: 'application/octet-stream',
    });
    inspectUploadedFileInBrowser(fakeIsoFile).then(setAuditReport);
  };

  const handleFileInspectChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const report = await inspectUploadedFileInBrowser(file);
    setAuditReport(report);
    if (report.safe_to_install && report.extracted_serial === 'SLES-53078') {
      setGames((prev) =>
        prev.map((g) => (g.id === 'spy-vs-spy-ps2' ? { ...g, installed: true } : g))
      );
    }
    e.target.value = '';
  };

  const handleInstallCoreClick = async (consoleGen: ConsoleGen) => {
    setErrorBanner(null);
    setInstallingEmu(consoleGen);
    try {
      await installEmulatorCoreOnDesktop(consoleGen);
      const updated = await fetchEmulatorsStatus();
      setEmulatorsStatus(updated);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    } finally {
      setInstallingEmu(null);
    }
  };

  const handleImportBiosClick = async (consoleGen: ConsoleGen) => {
    if (!isTauriDesktop()) {
      fileInputRef.current?.click();
      return;
    }
    setErrorBanner(null);
    try {
      const updated = await pickAndInstallBiosOnDesktop(consoleGen);
      setBiosList(updated);
    } catch (err) {
      setErrorBanner(err instanceof Error ? err.message : String(err));
    }
  };

  const controller = useGamepadNavigation({
    onPrev: activeTab === 'library' ? selectPrevGame : undefined,
    onNext: activeTab === 'library' ? selectNextGame : undefined,
    onPrimaryAction:
      activeTab === 'library' && selectedGame
        ? () => handlePlayNow(selectedGame)
        : undefined,
  });

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (activeTab !== 'library') return;
      if (e.key === 'ArrowRight') selectPrevGame();
      if (e.key === 'ArrowLeft') selectNextGame();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeTab, selectNextGame, selectPrevGame]);

  return (
    <div className="console-shell">
      <div
        className="ambient-backdrop"
        style={{
          backgroundImage: `url(${selectedGame?.cover_image || '/artworks/ps2_spy_vs_spy.jpg'})`,
        }}
      />
      <div className="ambient-scrim" />

      {/* Hidden fallback browser file input */}
      <input
        ref={fileInputRef}
        id="input-local-file-audit"
        type="file"
        accept=".iso,.chd,.bin,.cue,.pkg,.pbp,.zip"
        style={{ display: 'none' }}
        onChange={handleFileInspectChange}
      />

      <header className="console-topbar">
        <div className="brand-cluster">
          <div className="brand-mark" aria-hidden="true">
            <Gamepad2 size={24} />
          </div>
          <div>
            <div className="brand-title">SAUDI PLAY v{LAUNCHER_VERSION}</div>
            <div className="brand-subtitle">
              لانشر سوني الحقيقي • Windows 10 &amp; 11 ({isTauriDesktop() ? 'وضع التشغيل الفوري نشط' : 'معاينة الويب'})
            </div>
          </div>
        </div>

        <nav className="main-nav" aria-label="التنقل الرئيسي للانشر">
          <button
            id="nav-tab-library"
            type="button"
            className={`nav-tab ${activeTab === 'library' ? 'active' : ''}`}
            onClick={() => setActiveTab('library')}
          >
            <Library size={17} />
            <span>المكتبة والتشغيل الفوري</span>
          </button>
          <button
            id="nav-tab-store"
            type="button"
            className={`nav-tab ${activeTab === 'store' ? 'active' : ''}`}
            onClick={() => setActiveTab('store')}
          >
            <ShieldCheck size={17} />
            <span>التحميل الآمن وفحص Spy vs. Spy</span>
          </button>
          <button
            id="nav-tab-bios"
            type="button"
            className={`nav-tab ${activeTab === 'bios' ? 'active' : ''}`}
            onClick={() => setActiveTab('bios')}
          >
            <Cpu size={17} />
            <span>المحاكيات والبايوس</span>
          </button>
          <button
            id="nav-tab-settings"
            type="button"
            className={`nav-tab ${activeTab === 'settings' ? 'active' : ''}`}
            onClick={() => setActiveTab('settings')}
          >
            <SettingsIcon size={17} />
            <span>الإعدادات واليد</span>
          </button>
        </nav>

        <div className="system-status-strip">
          <button
            id="btn-topbar-check-updates"
            type="button"
            className="status-chip"
            style={{
              cursor: 'pointer',
              background: updateInfo?.update_available
                ? 'var(--ps-blue)'
                : 'var(--bg-elevated)',
              color: updateInfo?.update_available ? '#fff' : undefined,
              fontWeight: updateInfo?.update_available ? 600 : 400,
            }}
            onClick={() =>
              updateInfo?.update_available ? handleInstallNewRelease() : runUpdateCheck(true)
            }
          >
            <RefreshCw size={14} />
            <span>
              {checkingUpdate
                ? 'جاري فحص التحديثات...'
                : updateInfo?.update_available
                  ? `يوجد تحديث جديد (v${updateInfo.latest_version})!`
                  : `الإصدار v${LAUNCHER_VERSION} (محدّث ✓)`}
            </span>
          </button>

          <div className="status-chip" title={controller.controllerName}>
            <span className="status-dot" />
            <span>{controller.connected ? 'يد التحكم متصلة' : 'الدرع الأمني نشط'}</span>
          </div>
        </div>
      </header>

      <main className="console-main">
        {updateInfo?.update_available && (
          <section
            className="launch-toast"
            style={{
              background: 'hsla(212, 96%, 20%, 0.92)',
              borderColor: 'var(--ps-blue)',
            }}
            aria-live="polite"
          >
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '1rem',
                flexWrap: 'wrap',
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: '0.65rem' }}>
                <Sparkles size={20} color="#fff" />
                <div>
                  <div style={{ fontWeight: 700, fontSize: '0.98rem' }}>
                    يوجد تحديث جديد للانشر! ({updateInfo.release_title || `v${updateInfo.latest_version}`})
                  </div>
                  <div style={{ fontSize: '0.83rem', color: 'var(--text-secondary)' }}>
                    إصدارك الحالي v{updateInfo.current_version} — اضغط للتحديث التلقائي المباشر إلى الإصدار v{updateInfo.latest_version}
                  </div>
                </div>
              </div>

              <button
                id="btn-install-new-release-banner"
                type="button"
                className="btn-primary"
                disabled={installingUpdate}
                onClick={handleInstallNewRelease}
              >
                <Download size={17} />
                <span>
                  {installingUpdate
                    ? 'جاري تحميل التحديث...'
                    : `تحديث اللانشر الآن إلى v${updateInfo.latest_version}`}
                </span>
              </button>
            </div>
          </section>
        )}
        {busyBanner && (
          <div className="launch-toast" role="status">
            <div style={{ display: 'flex', alignItems: 'center', gap: '0.65rem', fontWeight: 600 }}>
              <RefreshCw size={18} />
              <span>{busyBanner}</span>
            </div>
          </div>
        )}

        {errorBanner && (
          <div
            className="launch-toast"
            style={{
              background: 'hsla(355, 82%, 18%, 0.92)',
              borderColor: 'hsla(355, 82%, 58%, 0.5)',
            }}
            role="alert"
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '1rem' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '0.65rem', fontWeight: 600 }}>
                <ShieldAlert size={19} color="var(--danger-red)" />
                <span>{errorBanner}</span>
              </div>
              <button
                type="button"
                className="btn-secondary"
                style={{ padding: '0.3rem 0.85rem', fontSize: '0.8rem' }}
                onClick={() => setErrorBanner(null)}
              >
                إغلاق
              </button>
            </div>
          </div>
        )}

        {activeTab === 'library' && selectedGame && (
          <>
            <div className="gen-selector-row">
              <div className="gen-pills" role="tablist" aria-label="تصفية حسب جيل بلايستيشن">
                {(['ALL', 'PS2', 'PS1', 'PS3', 'PS4'] as const).map((gen) => (
                  <button
                    key={gen}
                    id={`filter-gen-${gen.toLowerCase()}`}
                    type="button"
                    className={`gen-btn ${genFilter === gen ? 'active' : ''}`}
                    onClick={() => {
                      setGenFilter(gen);
                      setLastLaunchSpec(null);
                    }}
                  >
                    {gen === 'ALL' ? 'جميع الألعاب الحقيقية' : gen}
                  </button>
                ))}
              </div>

              <div style={{ display: 'flex', gap: '0.55rem', flexWrap: 'wrap' }}>
                {(['PS2', 'PS1', 'PS3', 'PS4'] as const).map((c) => (
                  <button
                    key={c}
                    id={`btn-import-any-${c.toLowerCase()}`}
                    type="button"
                    className="btn-secondary"
                    style={{ padding: '0.42rem 0.9rem', fontSize: '0.82rem' }}
                    onClick={() => handleImportNewCustomGame(c)}
                  >
                    <PlusCircle size={15} />
                    <span>إضافة لعبة {c} من جهازي</span>
                  </button>
                ))}
              </div>
            </div>

            {/* Hero Spotlight */}
            <section className="hero-stage" aria-labelledby="spotlight-game-title">
              <div className="hero-info">
                <div className="meta-badges">
                  <span className="badge badge-console">{selectedGame.console}</span>
                  <span className="badge badge-safe">
                    <ShieldCheck size={14} />
                    {selectedGame.installed
                      ? 'مثبتة ومفحوصة (جاهزة للإقلاع الفوري)'
                      : selectedGame.source_kind === 'homebrew_direct'
                        ? 'لعبة مجانية حقيقية (تُحمّل وتشتغل بضغطة واحدة)'
                        : 'ملف تعريف Redump رسمي مفحوص'}
                  </span>
                  <span className="badge badge-neutral">{selectedGame.target_fps}</span>
                  <span className="badge badge-neutral">{selectedGame.serial_id}</span>
                </div>

                <h1 id="spotlight-game-title" className="hero-heading">
                  {selectedGame.title_ar}
                </h1>
                <div className="hero-subtitle-en">
                  {selectedGame.title_en} • {selectedGame.release_year} • {selectedGame.genre_ar}
                </div>

                <p className="hero-description">{selectedGame.description_ar}</p>

                <div className="hero-actions">
                  <button
                    id="btn-launch-selected-game"
                    type="button"
                    className="btn-primary"
                    disabled={Boolean(busyBanner)}
                    onClick={() => handlePlayNow(selectedGame)}
                  >
                    <Play size={19} fill="currentColor" />
                    <span>
                      {selectedGame.installed
                        ? 'العب الآن بملء الشاشة'
                        : selectedGame.source_kind === 'homebrew_direct'
                          ? 'العب الآن (تحميل تلقائي + تشغيل فوري)'
                          : 'اختر ملف اللعبة وشغّلها فوراً (.iso / .chd / .zip / .7z)'}
                    </span>
                  </button>

                  <button
                    id="btn-open-store-from-hero"
                    type="button"
                    className="btn-secondary"
                    onClick={() => setActiveTab('store')}
                  >
                    <ShieldCheck size={17} />
                    <span>مختبر فحص Spy vs. Spy والتحميل السحابي</span>
                  </button>
                </div>
              </div>

              <div className="hero-artwork-frame">
                <img src={selectedGame.cover_image} alt={selectedGame.title_ar} />
              </div>
            </section>

            {lastLaunchSpec && (
              <section className="launch-toast" aria-live="polite">
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '1rem', flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '0.55rem', fontWeight: 600 }}>
                    <Sparkles size={18} />
                    <span>
                      تم إقلاع المحاكي فعلياً (PID: {lastLaunchSpec.launched_process_pid ?? 'Active'}) وتطبيق إعدادات {preset}!
                    </span>
                  </div>
                  <button
                    id="btn-dismiss-launch-spec"
                    type="button"
                    className="btn-secondary"
                    style={{ padding: '0.35rem 0.9rem', fontSize: '0.8rem' }}
                    onClick={() => setLastLaunchSpec(null)}
                  >
                    إخفاء السجل
                  </button>
                </div>
                <div className="code-mono">
                  &quot;{lastLaunchSpec.executable}&quot; {lastLaunchSpec.args.join(' ')}
                </div>
              </section>
            )}

            {/* Game Tiles */}
            <section aria-label="قائمة الألعاب">
              <div className="games-dock-grid">
                {visibleGames.map((game) => (
                  <button
                    key={game.id}
                    id={`game-tile-${game.id}`}
                    type="button"
                    className={`game-tile ${selectedGame.id === game.id ? 'selected' : ''}`}
                    onClick={() => {
                      setSelectedGameId(game.id);
                      setLastLaunchSpec(null);
                    }}
                  >
                    <div className="tile-thumb">
                      <img src={game.cover_image} alt={game.title_ar} />
                      <span className="tile-gen-tag">{game.console}</span>
                    </div>
                    <div className="tile-body">
                      <div className="tile-title">{game.title_ar}</div>
                      <div className="tile-meta">
                        <span>{game.serial_id}</span>
                        <span style={{ color: game.installed ? 'var(--safe-green)' : undefined }}>
                          {game.installed ? 'جاهزة للإقلاع ✓' : game.size_label}
                        </span>
                      </div>
                    </div>
                  </button>
                ))}
              </div>
            </section>
          </>
        )}

        {activeTab === 'store' && (
          <>
            <div className="section-header">
              <div>
                <h1>الألعاب الحقيقية وفحص أمان Spy vs. Spy (SLES-53078)</h1>
                <p>
                  حمّل ألعاب Homebrew حقيقية تشتغل فوراً، أو افحص واربط قرص Spy vs. Spy عبر البصمة الجنائية الرسمية لـ Redump.org ودرع الـ 5 طبقات.
                </p>
              </div>
            </div>

            <div className="two-col-layout">
              <section className="glass-panel" aria-label="الألعاب القابلة للتحميل والربط السحابي">
                <div className="panel-title">
                  <Download size={20} />
                  <span>التحميل السحابي الآمن (HTTPS Quarantine) والألعاب المفتوحة</span>
                </div>

                <div style={{ display: 'flex', gap: '0.6rem', flexWrap: 'wrap' }}>
                  <input
                    id="input-custom-https-game-url"
                    type="url"
                    placeholder="ضع رابط HTTPS مباشر لنسختك السحابية الخاصة (مثلاً .iso أو .chd لـ Spy vs. Spy)..."
                    className="input-field"
                    style={{ flex: 1, direction: 'ltr' }}
                    value={customDirectUrl}
                    onChange={(e) => setCustomDirectUrl(e.target.value)}
                  />
                  <button
                    id="btn-download-custom-https"
                    type="button"
                    className="btn-primary btn-blue"
                    disabled={Boolean(busyBanner)}
                    onClick={handleDownloadFromCustomUrl}
                  >
                    <Download size={16} />
                    <span>تحميل وفحص أمني</span>
                  </button>
                </div>

                <div className="store-list">
                  {games.map((item) => (
                    <div key={item.id} className="store-item">
                      <img src={item.cover_image} alt={item.title_ar} className="store-thumb" />
                      <div className="store-item-details">
                        <div style={{ display: 'flex', alignItems: 'center', gap: '0.5rem', flexWrap: 'wrap' }}>
                          <span className="badge badge-console">{item.console}</span>
                          <strong>{item.title_ar}</strong>
                        </div>
                        <div className="code-mono">
                          {item.redump_sha1
                            ? `Official Redump SHA-1: ${item.redump_sha1}`
                            : `Verified SHA-256: ${item.sha256.slice(0, 32)}...`}
                        </div>
                        <div style={{ fontSize: '0.82rem', color: 'var(--text-secondary)' }}>
                          {item.serial_id} • {item.target_fps}
                        </div>
                      </div>

                      <div>
                        <button
                          id={`btn-store-action-${item.id}`}
                          type="button"
                          className={item.installed ? 'btn-primary' : 'btn-primary btn-blue'}
                          disabled={Boolean(busyBanner)}
                          onClick={() => handlePlayNow(item)}
                        >
                          {item.installed ? (
                            <>
                              <Play size={16} fill="currentColor" />
                              <span>العب الآن</span>
                            </>
                          ) : item.source_kind === 'homebrew_direct' ? (
                            <>
                              <Download size={16} />
                              <span>تحميل وتشغيل</span>
                            </>
                          ) : (
                            <>
                              <FolderOpen size={16} />
                              <span>ربط وفحص ISO</span>
                            </>
                          )}
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              </section>

              {/* Spy vs. Spy Forensic Audit Lab */}
              <aside className="glass-panel" aria-label="تقرير فحص أمان Spy vs. Spy">
                <div className="panel-title">
                  <ShieldCheck size={20} color="var(--safe-green)" />
                  <span>فاحص قرص Spy vs. Spy [SLES-53078] الجنائي</span>
                </div>

                <p style={{ fontSize: '0.86rem', color: 'var(--text-secondary)' }}>
                  يتأكد اللانشر من سلامة لعبة <strong>Spy vs. Spy (PS2)</strong> عبر قراءة قطاع الإقلاع <code>SYSTEM.CNF (SLES_530.78)</code> ومطابقة بصمة القرص الأصلي النظيف <code>SHA-1: 7a6af6ba63d9668ee74fed77f8c6b763638e25c1</code> وحظر أي ملفات <code>MZ .exe</code> أو <code>[autorun]</code> ملغمة:
                </p>

                <div style={{ display: 'flex', gap: '0.55rem', flexWrap: 'wrap' }}>
                  <button
                    id="btn-inspect-local-file"
                    type="button"
                    className="btn-secondary"
                    style={{ flex: 1 }}
                    onClick={() => fileInputRef.current?.click()}
                  >
                    <Upload size={15} />
                    <span>افحص ملف ISO من جهازك</span>
                  </button>

                  <button
                    id="btn-verify-clean-spy-demo"
                    type="button"
                    className="btn-secondary"
                    style={{ flex: 1, borderColor: 'hsla(155, 74%, 45%, 0.45)' }}
                    onClick={handleVerifySpyVsSpyDemo}
                  >
                    <Disc size={15} color="var(--safe-green)" />
                    <span>تجربة فحص SLES-53078 السليم</span>
                  </button>

                  <button
                    id="btn-simulate-malware-block"
                    type="button"
                    className="btn-secondary"
                    style={{ flex: 1, borderColor: 'hsla(355, 82%, 58%, 0.45)' }}
                    onClick={handleSimulateMalwareTest}
                  >
                    <FileWarning size={15} color="var(--danger-red)" />
                    <span>تجربة حظر ملف ملغم</span>
                  </button>
                </div>

                {auditReport && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '0.75rem' }}>
                    <div
                      style={{
                        padding: '0.85rem',
                        borderRadius: 'var(--radius-sm)',
                        background: auditReport.safe_to_install
                          ? 'var(--safe-green-soft)'
                          : 'var(--danger-red-soft)',
                        display: 'flex',
                        alignItems: 'center',
                        gap: '0.65rem',
                        fontWeight: 600,
                        fontSize: '0.88rem',
                      }}
                    >
                      {auditReport.safe_to_install ? (
                        <ShieldCheck size={20} color="var(--safe-green)" />
                      ) : (
                        <ShieldAlert size={20} color="var(--danger-red)" />
                      )}
                      <span>{auditReport.summary_ar}</span>
                    </div>

                    <div className="code-mono">
                      File: {auditReport.file_name}
                      {auditReport.extracted_serial ? ` | Serial: ${auditReport.extracted_serial}` : ''}
                    </div>

                    <div className="security-layers-list">
                      {auditReport.layers.map((layer) => (
                        <div
                          key={layer.layer_number}
                          className={`layer-row ${layer.passed ? 'passed' : 'failed'}`}
                        >
                          <div style={{ marginTop: '2px' }}>
                            {layer.passed ? (
                              <CheckCircle2 size={17} color="var(--safe-green)" />
                            ) : (
                              <ShieldAlert size={17} color="var(--danger-red)" />
                            )}
                          </div>
                          <div>
                            <div className="layer-title">
                              الطبقة {layer.layer_number}: {layer.layer_name_ar}
                            </div>
                            <div className="layer-desc">{layer.details_ar}</div>
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </aside>
            </div>
          </>
        )}

        {activeTab === 'bios' && (
          <>
            <div className="section-header">
              <div>
                <h1>إدارة المحاكيات التلقائية والبايوس (Windows 10 &amp; 11)</h1>
                <p>
                  يقوم اللانشر بتحميل المحاكيات الرسمية (DuckStation, PCSX2, RPCS3, shadPS4) تلقائياً عند التشغيل أو بضغطة زر من هنا، مع اكتشاف واستيراد ملفات الـ BIOS.
                </p>
              </div>
              <button
                id="btn-reverify-embedded-bios"
                type="button"
                className="btn-secondary"
                onClick={() => {
                  fetchEmbeddedBiosStatus().then(setBiosList);
                  fetchEmulatorsStatus().then(setEmulatorsStatus);
                }}
              >
                <RefreshCw size={16} />
                <span>تحديث الحالة</span>
              </button>
            </div>

            {hardware && (
              <section className="glass-panel" aria-label="تقرير فحص عتاد الجهاز">
                <div className="panel-title">
                  <Cpu size={20} color="var(--ps-blue)" />
                  <span>فاحص توافق جهازك (Hardware Inspector)</span>
                </div>
                <p style={{ color: 'var(--text-secondary)', fontSize: '0.93rem' }}>
                  {hardware.summary_ar}
                </p>
              </section>
            )}

            <section className="cards-grid-2" aria-label="حالة المحاكيات والبايوس لكل جيل">
              {biosList.map((bios) => {
                const emuState = emulatorsStatus.find((e) => e.console === bios.console);
                return (
                  <article key={bios.console} className="bios-card">
                    <div className="bios-card-top">
                      <div style={{ display: 'flex', alignItems: 'center', gap: '0.6rem' }}>
                        <span className="badge badge-console">{bios.console}</span>
                        <strong style={{ fontSize: '1.05rem' }}>{bios.emulator}</strong>
                      </div>
                      <span className={emuState?.installed ? 'badge badge-safe' : 'badge badge-neutral'}>
                        <FolderCheck size={14} />
                        {emuState?.installed ? 'المحاكي مثبت ✓' : 'يُثبّت تلقائياً'}
                      </span>
                    </div>

                    <p style={{ fontSize: '0.86rem', color: 'var(--text-secondary)' }}>
                      {bios.mode_label_ar}
                    </p>

                    <div className="code-mono">{bios.target_directory}</div>

                    {bios.detected_files.length > 0 && (
                      <div className="file-tag-list">
                        {bios.detected_files.map((f) => (
                          <span key={f} className="file-tag">
                            {f}
                          </span>
                        ))}
                      </div>
                    )}

                    <div style={{ display: 'flex', gap: '0.6rem', marginTop: '0.35rem', flexWrap: 'wrap' }}>
                      <button
                        id={`btn-install-core-${bios.console.toLowerCase()}`}
                        type="button"
                        className="btn-secondary"
                        style={{ padding: '0.45rem 0.95rem', fontSize: '0.82rem' }}
                        disabled={installingEmu === bios.console}
                        onClick={() => handleInstallCoreClick(bios.console)}
                      >
                        <Download size={15} />
                        <span>
                          {installingEmu === bios.console
                            ? 'جاري تحميل المحاكي الرسمي...'
                            : emuState?.installed
                              ? 'فحص / إعادة ربط المحاكي'
                              : `تثبيت ${bios.emulator} تلقائياً`}
                        </span>
                      </button>

                      <button
                        id={`btn-import-bios-${bios.console.toLowerCase()}`}
                        type="button"
                        className="btn-secondary"
                        style={{ padding: '0.45rem 0.95rem', fontSize: '0.82rem' }}
                        onClick={() => handleImportBiosClick(bios.console)}
                      >
                        <FolderOpen size={15} />
                        <span>استيراد ملف BIOS</span>
                      </button>
                    </div>
                  </article>
                );
              })}
            </section>
          </>
        )}

        {activeTab === 'settings' && (
          <>
            <div className="section-header">
              <div>
                <h1>إعدادات الجرافيكس التلقائية ويد التحكم والتخزين</h1>
                <p>
                  يقوم اللانشر بكتابة ملفات الإعدادات (INI / YAML / TOML) تلقائياً قبل إقلاع كل لعبة دون الحاجة لضبط كل محاكي يدوياً.
                </p>
              </div>
            </div>

            <section className="glass-panel" aria-label="اختيار مستوى الجرافيكس">
              <div className="panel-title">
                <Sparkles size={20} color="var(--ps-blue)" />
                <span>ملف دقة الرسوميات الموحد (Vulkan / DirectX 12 Auto-Preset)</span>
              </div>

              <div className="preset-options">
                {(
                  [
                    {
                      key: 'Performance1080p',
                      title: 'الأداء السريع (720p / 1080p)',
                      desc: 'مخصص للأجهزة الاقتصادية واللابتوبات لضمان سرعة 60 إطاراً مستقرة.',
                    },
                    {
                      key: 'Balanced1440p',
                      title: 'التوازن المثالي (2K / 1440p)',
                      desc: 'رفع الدقة إلى 1440p مع تنعيم الحواف وتجميع شيدرز غير متزامن للأجهزة المتوسطة.',
                    },
                    {
                      key: 'Ultra4k',
                      title: 'الدقة الفائقة (4K UHD + Multitap)',
                      desc: 'أقصى جودة بصرية 2160p مع فلترة 16x Anisotropic وتفعيل Widescreen تلقائياً.',
                    },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.key}
                    id={`btn-preset-${opt.key}`}
                    type="button"
                    className={`preset-card ${preset === opt.key ? 'active' : ''}`}
                    onClick={() => setPreset(opt.key)}
                  >
                    <strong>{opt.title}</strong>
                    <span style={{ fontSize: '0.83rem', color: 'var(--text-secondary)' }}>
                      {opt.desc}
                    </span>
                  </button>
                ))}
              </div>
            </section>

            <div className="cards-grid-2">
              <section className="glass-panel" aria-label="حالة يد التحكم">
                <div className="panel-title">
                  <Gamepad2 size={20} color="var(--safe-green)" />
                  <span>يد التحكم (DualSense / DualShock 4 / Xbox XInput)</span>
                </div>
                <p style={{ fontSize: '0.9rem', color: 'var(--text-secondary)' }}>
                  الحالة الحالية: <strong>{controller.controllerName}</strong>
                </p>
                <p style={{ fontSize: '0.84rem', color: 'var(--text-muted)' }}>
                  في لعبة Spy vs. Spy يتم تفعيل MultitapPort1 تلقائياً لدعم حتى 4 أيادي تحكم محلية.
                </p>
              </section>

              <section className="glass-panel" aria-label="وضع التشغيل المحمول ومسار التخزين">
                <div className="panel-title">
                  <HardDrive size={20} color="var(--amber-gold)" />
                  <span>وضع التشغيل والتخزين على Windows 10 &amp; 11</span>
                </div>
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '1rem' }}>
                  <div>
                    <strong>وضع النسخة المحمولة (Portable Mode)</strong>
                    <div style={{ fontSize: '0.82rem', color: 'var(--text-secondary)' }}>
                      ضع ملف <code>portable.flag</code> بجانب البرنامج لحفظ المحاكيات والألعاب على هاردسك خارجي.
                    </div>
                  </div>
                  <button
                    id="btn-toggle-portable-mode"
                    type="button"
                    className={`gen-btn ${portableMode ? 'active' : ''}`}
                    onClick={() => setPortableMode((v) => !v)}
                  >
                    {portableMode ? 'مفعّل ✓' : 'معطّل'}
                  </button>
                </div>
              </section>
            </div>
          </>
        )}
      </main>
    </div>
  );
}

export default App;
