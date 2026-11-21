/*
 * Copyright (C) 2026  Halantar
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://gnu.org>.
 */

/*
  Приглушение музыки под голос.

  Музыка из доната, шумотека и озвучка идут в один эфирный микс. Когда
  говорит голос — внутренний TTS, аудио озвучки от DonationAlerts, звук
  алерта или шумотеки, — музыка уходит вниз и так же плавно возвращается.
  Иначе трек перекрывает пожелание доната, и зритель не слышит ни того,
  ни другого.

  Модуль не знает про конкретные виджеты. Тот, кто играет музыку, регистрирует
  «приёмник громкости»; тот, кто говорит, берёт «захват» на время речи.
  Считать это множителем к уже выставленной громкости элемента, а не через
  Web Audio, приходится сознательно: `createMediaElementSource` глушит чужие
  медиа без CORS, а треки донатов приходят с чужих хостов.
*/
(function (root, factory) {
  const AudioMix = factory();

  if (typeof module !== "undefined" && module.exports) {
    module.exports = AudioMix;
  } else {
    root.OSEAudioMix = AudioMix;
  }
})(typeof window !== "undefined" ? window : globalThis, function () {
  "use strict";

  // −11 дБ: голос остаётся разборчивым, но трек ещё слышно под ним.
  const DUCK_LEVEL = 0.28;
  // Плавный уход и возврат — без ступеньки на слух, но и без задержки:
  // за 300 мс речь ещё не началась по-настоящему.
  const RAMP_MS = 300;
  const STEP_MS = 30;

  const sinks = new Set();
  let holds = 0;
  let level = 1;
  let rampTimer = null;

  function setLevel(value) {
    level = value;
    for (const sink of sinks) {
      try {
        sink(value);
      } catch (_) {
        /* приёмник размонтирован — не повод падать всему миксу */
      }
    }
  }

  function stopRamp() {
    if (rampTimer !== null) {
      clearInterval(rampTimer);
      rampTimer = null;
    }
  }

  function rampTo(target) {
    stopRamp();
    const from = level;
    if (from === target) {
      setLevel(target);
      return;
    }
    const steps = Math.max(1, Math.round(RAMP_MS / STEP_MS));
    let step = 0;
    rampTimer = setInterval(() => {
      step += 1;
      setLevel(step >= steps ? target : from + (target - from) * (step / steps));
      if (step >= steps) stopRamp();
    }, STEP_MS);
  }

  /**
   * Зарегистрировать приёмник: `sink(множитель)` вызывается сразу и на каждое
   * изменение. Возвращает функцию отписки.
   */
  function registerSink(sink) {
    if (typeof sink !== "function") return () => {};
    sinks.add(sink);
    try {
      sink(level);
    } catch (_) {
      /* приёмник уже размонтирован */
    }
    return () => {
      sinks.delete(sink);
    };
  }

  /**
   * Взять захват на время голоса. Возвращает idempotent-функцию освобождения:
   * два вызова `onend` и `onerror` не должны вернуть музыку дважды.
   */
  function hold() {
    holds += 1;
    rampTo(DUCK_LEVEL);
    let released = false;
    return function release() {
      if (released) return;
      released = true;
      holds = Math.max(0, holds - 1);
      if (holds === 0) rampTo(1);
    };
  }

  /** Текущий множитель: 1 — музыка играет как задано, меньше — приглушена. */
  function ducking() {
    return level;
  }

  /** Сброс состояния — для тестов. */
  function reset() {
    stopRamp();
    sinks.clear();
    holds = 0;
    level = 1;
  }

  return { registerSink, hold, ducking, reset, DUCK_LEVEL };
});
