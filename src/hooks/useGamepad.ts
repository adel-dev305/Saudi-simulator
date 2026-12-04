import { useEffect, useState } from 'react';

export interface ControllerState {
  connected: boolean;
  controllerName: string;
  lastAction: string | null;
}

/**
 * Listens for connected PlayStation DualSense / DualShock 4 / Xbox controllers via Web Gamepad API
 * and triggers left/right/launch callbacks for true Console / Big-Picture navigation on Windows 10 & 11.
 */
export function useGamepadNavigation(handlers: {
  onPrev?: () => void;
  onNext?: () => void;
  onPrimaryAction?: () => void;
}): ControllerState {
  const [state, setState] = useState<ControllerState>({
    connected: false,
    controllerName: 'لوحة المفاتيح (جاهز لتوصيل يد PS5 / PS4 / Xbox)',
    lastAction: null,
  });

  useEffect(() => {
    const onConnect = (e: GamepadEvent) => {
      setState({
        connected: true,
        controllerName: e.gamepad.id || 'DualSense Wireless Controller',
        lastAction: 'تم توصيل يد التحكم',
      });
    };
    const onDisconnect = () => {
      setState({
        connected: false,
        controllerName: 'لوحة المفاتيح (جاهز لتوصيل يد PS5 / PS4 / Xbox)',
        lastAction: 'تم فصل يد التحكم',
      });
    };

    window.addEventListener('gamepadconnected', onConnect);
    window.addEventListener('gamepaddisconnected', onDisconnect);

    let lastInputTime = 0;
    let rafId = 0;

    const poll = (now: number) => {
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      const activePad = pads.find((p): p is Gamepad => p !== null && p.connected);
      if (activePad) {
        setState((prev) =>
          prev.connected
            ? prev
            : {
                connected: true,
                controllerName: activePad.id || 'PlayStation Controller',
                lastAction: null,
              }
        );

        if (now - lastInputTime > 220) {
          const dpadLeft = activePad.buttons[14]?.pressed || (activePad.axes[0] ?? 0) < -0.6;
          const dpadRight = activePad.buttons[15]?.pressed || (activePad.axes[0] ?? 0) > 0.6;
          const crossBtn = activePad.buttons[0]?.pressed;

          if (dpadRight) {
            // In RTL layout, right moves to previous card
            handlers.onPrev?.();
            lastInputTime = now;
          } else if (dpadLeft) {
            // In RTL layout, left moves to next card
            handlers.onNext?.();
            lastInputTime = now;
          } else if (crossBtn) {
            handlers.onPrimaryAction?.();
            lastInputTime = now;
          }
        }
      }
      rafId = requestAnimationFrame(poll);
    };

    rafId = requestAnimationFrame(poll);

    return () => {
      window.removeEventListener('gamepadconnected', onConnect);
      window.removeEventListener('gamepaddisconnected', onDisconnect);
      cancelAnimationFrame(rafId);
    };
  }, [handlers]);

  return state;
}
