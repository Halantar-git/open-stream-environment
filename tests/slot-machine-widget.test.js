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
  Проверка слот-машины.

  Анимацию здесь не поднять — тесту нужен только разбор конфига и правило
  запуска: именно они ломаются тише всего. Неверный порог, лишний или
  потерянный барабан в конфиге видны только в эфире, на глазах зрителей.
*/

const WidgetSlotMachine = require("../overlay/widgets/slot-machine-widget");

describe("Слот-машина: разбор конфига", () => {
  test("барабаны приводятся к 2–5 штукам по 5 секторов", () => {
    const reels = WidgetSlotMachine.sanitizeReels([
      ["a", "b"],
      ["c", "d", "e", "f", "g", "h"],
      ["i", "j", "k", "l", "m"],
      ["n"],
      ["o"],
      ["лишний"],
    ]);
    expect(reels.length).toBe(5);
    expect(reels[0]).toEqual(["a", "b", "", "", ""]);
    expect(reels[1]).toEqual(["c", "d", "e", "f", "g"]);
    expect(reels[4]).toEqual(["o", "", "", "", ""]);
  });

  test("пустой и битый конфиг даёт два пустых барабана", () => {
    expect(WidgetSlotMachine.sanitizeReels(undefined)).toEqual([
      ["", "", "", "", ""],
      ["", "", "", "", ""],
    ]);
    expect(WidgetSlotMachine.sanitizeReels("мусор")).toEqual([
      ["", "", "", "", ""],
      ["", "", "", "", ""],
    ]);
  });

  test("одного барабана мало — добирается второй", () => {
    const reels = WidgetSlotMachine.sanitizeReels([["a", "b", "c", "d", "e"]]);
    expect(reels.length).toBe(2);
    expect(reels[1]).toEqual(["", "", "", "", ""]);
  });

  test("подписи обрезаются по пробелам и длине", () => {
    const reels = WidgetSlotMachine.sanitizeReels([["  Длинная подпись на двадцать четыре знака и больше  "]]);
    expect(reels[0][0]).toBe("Длинная подпись на двадц");
    expect(reels[0][0].length).toBeLessThanOrEqual(24);
  });
});

describe("Слот-машина: правило запуска", () => {
  test("срабатывает от разового доната не ниже порога", () => {
    const config = { minDonation: 100 };
    expect(WidgetSlotMachine.shouldSpin(config, { kind: "donation", amount: 100 })).toBe(true);
    expect(WidgetSlotMachine.shouldSpin(config, { kind: "donation", amount: 300 })).toBe(true);
    expect(WidgetSlotMachine.shouldSpin(config, { kind: "donation", amount: 99 })).toBe(false);
  });

  test("другие события не запускают барабаны", () => {
    const config = { minDonation: 0 };
    expect(WidgetSlotMachine.shouldSpin(config, { kind: "follow", amount: 500 })).toBe(false);
    expect(WidgetSlotMachine.shouldSpin(config, { kind: "cheer", amount: 250 })).toBe(false);
    expect(WidgetSlotMachine.shouldSpin(config, null)).toBe(false);
  });

  test("порог по умолчанию — 100, отрицательный прижимается к нулю", () => {
    expect(WidgetSlotMachine.threshold({})).toBe(100);
    expect(WidgetSlotMachine.threshold({ minDonation: -50 })).toBe(0);
    expect(WidgetSlotMachine.shouldSpin({}, { kind: "donation", amount: 100 })).toBe(true);
  });

  test("донат без суммы не запускает машину", () => {
    expect(WidgetSlotMachine.shouldSpin({ minDonation: 0 }, { kind: "donation" })).toBe(false);
  });
});

describe("Слот-машина: выбор исходов", () => {
  test("каждый барабан получает сектор 0–4", () => {
    const rolls = [0, 0.2, 0.4, 0.6, 0.8, 0.999999];
    let i = 0;
    const winners = WidgetSlotMachine.pickWinners(rolls.length, () => rolls[i++]);
    expect(winners).toEqual([0, 1, 2, 3, 4, 4]);
  });

  test("крайние значения random не выходят за границы", () => {
    expect(WidgetSlotMachine.pickWinners(3, () => 1)).toEqual([4, 4, 4]);
    expect(WidgetSlotMachine.pickWinners(3, () => 0)).toEqual([0, 0, 0]);
  });
});

describe("Слот-машина: серверный бросок", () => {
  test("берёт первые сектора из slotRoll", () => {
    expect(WidgetSlotMachine.winnersFromRoll([1, 3, 0, 4, 2], 3)).toEqual([1, 3, 0]);
    expect(WidgetSlotMachine.winnersFromRoll([2, 2], 2)).toEqual([2, 2]);
  });

  test("короткий или битый бросок — кидаем сами", () => {
    const first = WidgetSlotMachine.winnersFromRoll(undefined, 3);
    expect(first.length).toBe(3);
    expect(first.every((n) => n >= 0 && n < 5)).toBe(true);
    const short = WidgetSlotMachine.winnersFromRoll([1], 3);
    expect(short.length).toBe(3);
  });

  test("выходящие за границы значения прижимаются к 0..4", () => {
    expect(WidgetSlotMachine.winnersFromRoll([-2, 9, "3"], 3)).toEqual([0, 4, 3]);
  });
});

describe("Слот-машина: вывод результата в алерт", () => {
  const fakeWidget = (sink) => ({
    context: {
      bus: { emit: (type, payload) => sink.push({ type, payload }) },
      EVENT_TYPES: { ALERT: "alert" },
    },
  });

  test("выпавшая фраза уходит в алерт slot_result", () => {
    const sent = [];
    WidgetSlotMachine.prototype._emitAlert.call(fakeWidget(sent), "Кто · Бот · Сегодня", 5000);
    expect(sent).toEqual([
      {
        type: "alert",
        payload: { kind: "slot_result", user: "Кто · Бот · Сегодня", phrase: "Кто · Бот · Сегодня", durationMs: 5000 },
      },
    ]);
  });

  test("пустая фраза и отсутствие шины не приводят к алерту", () => {
    const sent = [];
    WidgetSlotMachine.prototype._emitAlert.call(fakeWidget(sent), "", 5000);
    expect(sent).toEqual([]);
    WidgetSlotMachine.prototype._emitAlert.call({ context: {} }, "Есть", 5000);
  });
});
