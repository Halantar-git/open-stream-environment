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
  Приглушение музыки под голос (overlay/audio-mix.js): приёмники громкости,
  захваты на время речи и плавный возврат. Времени здесь нет — только логика,
  поэтому таймеры подменяются и проверяются по шагам.
*/

const AudioMix = require("../overlay/audio-mix");

beforeEach(() => {
  jest.useFakeTimers();
  AudioMix.reset();
});

afterEach(() => {
  jest.useRealTimers();
});

describe("audio-mix", () => {
  test("новый приёмник сразу получает текущий множитель", () => {
    const seen = [];
    AudioMix.registerSink((level) => seen.push(level));
    expect(seen).toEqual([1]);
  });

  test("захват приглушает музыку, освобождение возвращает", () => {
    const seen = [];
    AudioMix.registerSink((level) => seen.push(level));

    const release = AudioMix.hold();
    jest.advanceTimersByTime(400);
    expect(AudioMix.ducking()).toBeCloseTo(AudioMix.DUCK_LEVEL, 5);
    // Возврат не мгновенный: в приёмник приходили промежуточные значения.
    expect(seen.length).toBeGreaterThan(2);

    release();
    jest.advanceTimersByTime(400);
    expect(AudioMix.ducking()).toBe(1);
  });

  test("несколько голосов: музыка возвращается после последнего", () => {
    const first = AudioMix.hold();
    const second = AudioMix.hold();
    jest.advanceTimersByTime(400);
    expect(AudioMix.ducking()).toBeCloseTo(AudioMix.DUCK_LEVEL, 5);

    first();
    jest.advanceTimersByTime(400);
    // Второй голос ещё говорит — музыка остаётся тихой.
    expect(AudioMix.ducking()).toBeCloseTo(AudioMix.DUCK_LEVEL, 5);

    second();
    jest.advanceTimersByTime(400);
    expect(AudioMix.ducking()).toBe(1);
  });

  test("двойное освобождение ничего не ломает", () => {
    const release = AudioMix.hold();
    jest.advanceTimersByTime(400);
    release();
    release();
    jest.advanceTimersByTime(400);
    expect(AudioMix.ducking()).toBe(1);

    // Счётчик захватов не ушёл в минус: следующий захват снова приглушает.
    const again = AudioMix.hold();
    jest.advanceTimersByTime(400);
    expect(AudioMix.ducking()).toBeCloseTo(AudioMix.DUCK_LEVEL, 5);
    again();
    jest.advanceTimersByTime(400);
    expect(AudioMix.ducking()).toBe(1);
  });

  test("отписавшийся приёмник больше не получает значений", () => {
    let calls = 0;
    const off = AudioMix.registerSink(() => {
      calls += 1;
    });
    expect(calls).toBe(1);
    off();

    const release = AudioMix.hold();
    jest.advanceTimersByTime(400);
    expect(calls).toBe(1);
    release();
    jest.advanceTimersByTime(400);
    expect(calls).toBe(1);
  });

  test("ошибка в одном приёмнике не мешает остальным", () => {
    const seen = [];
    AudioMix.registerSink(() => {
      throw new Error("приёмник размонтирован");
    });
    AudioMix.registerSink((level) => seen.push(level));

    const release = AudioMix.hold();
    jest.advanceTimersByTime(400);
    expect(seen[seen.length - 1]).toBeCloseTo(AudioMix.DUCK_LEVEL, 5);
    release();
    jest.advanceTimersByTime(400);
    expect(seen[seen.length - 1]).toBe(1);
  });

  test("глубина приглушения — примерно −11 дБ", () => {
    expect(AudioMix.DUCK_LEVEL).toBeGreaterThan(0);
    expect(AudioMix.DUCK_LEVEL).toBeLessThan(1);
    // 20·log10(0.28) ≈ −11 дБ.
    expect(20 * Math.log10(AudioMix.DUCK_LEVEL)).toBeLessThan(-10);
    expect(20 * Math.log10(AudioMix.DUCK_LEVEL)).toBeGreaterThan(-12);
  });
});
