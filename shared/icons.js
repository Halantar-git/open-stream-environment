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
  Minimal hand-drawn icon set (stroke-based, matches M3's outlined icon
  style) so neither the overlay nor the control panel need an external
  icon font/library. Isomorphic export, same pattern as events.js.
*/
(function (root) {
  const stroke = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"';

  const ICONS = {
    // alert kinds
    follow: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 21s-7-4.35-9.5-8.5C.8 8.9 2.6 5 6.2 5c2 0 3.3 1 4.8 2.7C12.5 6 13.8 5 15.8 5c3.6 0 5.4 3.9 3.7 7.5C19 16.65 12 21 12 21z"/></svg>`,
    sub: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2l2.4 5.8L20 9l-4.6 3.8L16.9 19 12 15.6 7.1 19l1.5-6.2L4 9l5.6-1.2L12 2z"/></svg>`,
    gift_sub: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="9" width="18" height="12" rx="1.5"/><path d="M3 13h18M12 9v12"/><path d="M12 9C9 9 7.5 7.7 7.5 6.2 7.5 5 8.4 4 9.7 4 11 4 12 6 12 9zM12 9c3 0 4.5-1.3 4.5-2.8 0-1.2-.9-2.2-2.2-2.2-1.3 0-2.3 2-2.3 5z"/></svg>`,
    cheer: `<svg viewBox="0 0 24 24" ${stroke}><path d="M13 2 4 14h6l-1 8 10-13h-6l1-7z"/></svg>`,
    donation: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M12 7v10M9 9.5c0-1.1 1.2-2 2.8-2 1.7 0 2.8.8 2.8 2s-1.1 1.7-2.8 2c-1.7.3-2.8.9-2.8 2.1 0 1.2 1.2 2.1 2.8 2.1 1.6 0 2.8-.7 2.8-1.9"/></svg>`,
    boosty_sub: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2c3 2.5 4.5 6 4.5 9.5l-2 2V21h-5v-7.5l-2-2C7.5 8 9 4.5 12 2z"/><circle cx="12" cy="9" r="1.5"/></svg>`,
    boosty_resub: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2c3 2.5 4.5 6 4.5 9.5l-2 2V21h-5v-7.5l-2-2C7.5 8 9 4.5 12 2z"/><circle cx="12" cy="9" r="1.5"/><path d="M20 3v5M17.5 5.5H22.5"/></svg>`,
    reward: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="8" r="5"/><path d="M8.2 13 7 21l5-3 5 3-1.2-8"/></svg>`,
    ai: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 3l1.7 4.3L18 9l-4.3 1.7L12 15l-1.7-4.3L6 9l4.3-1.7L12 3z"/><path d="M5 15l.9 2.1L8 18l-2.1.9L5 21l-.9-2.1L2 18l2.1-.9L5 15z"/></svg>`,
    raid: `<svg viewBox="0 0 24 24" ${stroke}><path d="M3 12h10M9 7l5 5-5 5"/><circle cx="17.5" cy="8" r="1.6"/><circle cx="19.5" cy="13" r="1.6"/><circle cx="17.5" cy="18" r="1.6"/></svg>`,
    hype_train: `<svg viewBox="0 0 24 24" ${stroke}><path d="M5 4h10a3 3 0 0 1 3 3v8H5z"/><path d="M5 11h13M5 15h13"/><circle cx="8" cy="18.5" r="1.5"/><circle cx="15" cy="18.5" r="1.5"/><path d="M3 7H1.5M3 11H1.5"/></svg>`,
    slot_result: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="4" width="5" height="16" rx="1.5"/><rect x="9.5" y="4" width="5" height="16" rx="1.5"/><rect x="16" y="4" width="5" height="16" rx="1.5"/><path d="M2 12h20"/><path d="M5.5 8v.5M12 8v.5M18.5 8v.5M5.5 16v.5M12 16v.5M18.5 16v.5"/></svg>`,
    // widget-type icons for the editor library rail
    widgetAlerts: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2v3M12 19v3M4.2 4.2l2.1 2.1M17.7 17.7l2.1 2.1M2 12h3M19 12h3M4.2 19.8l2.1-2.1M17.7 6.3l2.1-2.1"/><circle cx="12" cy="12" r="3.4"/></svg>`,
    widgetGoal: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5"/><circle cx="12" cy="12" r="1.2" fill="currentColor"/></svg>`,
    widgetHypeTrain: `<svg viewBox="0 0 24 24" ${stroke}><path d="M3 6h9a2 2 0 0 1 2 2v7H3z"/><path d="M3 11h11M3 15h11"/><circle cx="6" cy="18.5" r="1.4"/><circle cx="11" cy="18.5" r="1.4"/><path d="M17 10l3 3-3 3M20 13h-2" stroke-width="1.6"/></svg>`,
    widgetGoalHype: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="5" width="18" height="14" rx="1.5"/><path d="M6 15h6" stroke-width="2.2"/><path d="M15 9l3 3-3 3M18 12h-4" stroke-width="1.6"/></svg>`,
    widgetChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/></svg>`,
    widgetRecent: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/></svg>`,
    widgetTicker: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 7h12M4 12h16M4 17h9"/><path d="M19 5l2 2-2 2"/></svg>`,
    widgetCustom: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="3" width="7.5" height="7.5" rx="1"/><rect x="13.5" y="3" width="7.5" height="4.5" rx="1"/><rect x="13.5" y="9" width="7.5" height="12" rx="1"/><rect x="3" y="12.5" width="7.5" height="8.5" rx="1"/></svg>`,
    widgetTimeline: `<svg viewBox="0 0 24 24" ${stroke}><rect x="2.5" y="4.5" width="13" height="4.5" rx="1.4"/><rect x="4.5" y="11" width="13" height="4" rx="1.4"/><rect x="6.5" y="17" width="11" height="3.5" rx="1.4"/><path d="M19 2.8l.8 1.9 1.9.8-1.9.8-.8 1.9-.8-1.9-1.9-.8 1.9-.8z"/></svg>`,
    widgetStat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 19h16M8 19V9M13 19V5M18 19v-7"/></svg>`,
    widgetSocial: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="7" width="18" height="10" rx="5"/><circle cx="8" cy="12" r="1.5" fill="currentColor" stroke="none"/></svg>`,
    widgetParticipants: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="9" cy="8" r="3"/><path d="M3.5 19c0-3 2.5-5 5.5-5s5.5 2 5.5 5"/><circle cx="17" cy="9" r="2.5"/><path d="M15.5 14.2c2.6.3 4.5 2.2 4.5 4.8"/></svg>`,
    widgetTimer: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="13" r="8"/><path d="M12 8v5l3 2M9 2h6M12 2v3"/></svg>`,
    widgetMic: `<svg viewBox="0 0 24 24" ${stroke}><path d="M3 12h2M7 8v8M11 5v14M15 9v6M19 12h2"/></svg>`,
    widgetWebcam: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="6" width="12" height="12" rx="2"/><path d="M15 10.5l6-3v9l-6-3"/></svg>`,
    widgetDeath: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 3a8 8 0 0 0-8 8c0 2.6 1.1 4.3 2.4 5.6V19a1 1 0 0 0 1 1h2.6v-2h4v2H16a1 1 0 0 0 1-1v-2.4C18.9 15.3 20 13.6 20 11a8 8 0 0 0-8-8z"/><circle cx="9" cy="10.5" r="1.3" fill="currentColor" stroke="none"/><circle cx="15" cy="10.5" r="1.3" fill="currentColor" stroke="none"/><path d="M9 14h6"/></svg>`,
    widgetSoundboard: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 9v6h4l5 4V5L8 9H4z"/><path d="M16.5 8.5a5 5 0 0 1 0 7"/><path d="M19 6a8.5 8.5 0 0 1 0 12"/></svg>`,
    widgetGarland: `<svg viewBox="0 0 24 24" ${stroke}><path d="M2 5.5C5 16 19 16 22 5.5"/><path d="M6 11.2v1.9M12 13.2v1.9M18 11.2v1.9"/><circle cx="6" cy="15" r="2.1" fill="currentColor" stroke="none"/><circle cx="12" cy="17" r="2.1" fill="currentColor" stroke="none"/><circle cx="18" cy="15" r="2.1" fill="currentColor" stroke="none"/></svg>`,
    widgetSnow: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2.5v19M4.4 7.2l15.2 9.6M19.6 7.2 4.4 16.8"/><path d="M9.8 5 12 7.2 14.2 5M9.8 19 12 16.8 14.2 19"/></svg>`,
    widgetSlot: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="4" width="5" height="16" rx="1.5"/><rect x="9.5" y="4" width="5" height="16" rx="1.5"/><rect x="16" y="4" width="5" height="16" rx="1.5"/><path d="M5.5 8v.6M5.5 12v.6M5.5 16v.6M12 8v.6M12 12v.6M12 16v.6M18.5 8v.6M18.5 12v.6M18.5 16v.6"/></svg>`,
    widgetGrimHex: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 3l7.8 4.5v9L12 21l-7.8-4.5v-9L12 3z"/><path d="M12 8l4.5 2.6v5.2L12 18.4 7.5 15.8v-5.2L12 8z"/></svg>`,
    widgetMusain: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 9h13v5a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5V9z"/><path d="M17 10h1a2.5 2.5 0 0 1 0 5h-1"/><path d="M8 4c0 1-.8 1-.8 2M12 4c0 1-.8 1-.8 2"/></svg>`,
    widgetGrimHexChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><path d="M8 9h8M8 12h5"/></svg>`,
    widgetGrimHexGoal: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="6" cy="12" r="3.2"/><circle cx="12" cy="12" r="3.2"/><circle cx="18" cy="12" r="3.2"/></svg>`,
    widgetGrimHexHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="9" r="5"/><path d="M9 13l-2 8 5-3 5 3-2-8"/></svg>`,
    widgetUecTransfer: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2.4l8.2 4.7v9.8L12 21.6l-8.2-4.7V7.1L12 2.4z"/><path d="M12 6.2l4.9 2.8v5.9L12 17.8l-4.9-2.9V9L12 6.2z"/><path d="M12 9.4l2.2 1.3v2.6L12 14.6l-2.2-1.3v-2.6L12 9.4z" fill="currentColor" stroke="none"/></svg>`,
    widgetGrimHexRadar: `<svg viewBox="0 0 24 24" ${stroke}><ellipse cx="12" cy="12" rx="9" ry="4.5"/><ellipse cx="12" cy="12" rx="5" ry="2.5"/><path d="M12 3v18M3 12h18"/><path d="M12 9.5l1.6 2.5-1.6-2.5z"/></svg>`,
    widgetNuclear: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="8.4"/><circle cx="12" cy="12" r="2.1" fill="currentColor" stroke="none"/><path d="M12 12 L7.8 4.73 A8.4 8.4 0 0 1 16.2 4.73 Z" fill="currentColor" stroke="none"/><path d="M12 12 L7.8 4.73 A8.4 8.4 0 0 1 16.2 4.73 Z" fill="currentColor" stroke="none" transform="rotate(120 12 12)"/><path d="M12 12 L7.8 4.73 A8.4 8.4 0 0 1 16.2 4.73 Z" fill="currentColor" stroke="none" transform="rotate(240 12 12)"/></svg>`,
    widgetNuclearChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><circle cx="12" cy="10.5" r="1.6" fill="currentColor" stroke="none"/><path d="M12 10.5l-1.3-3M12 10.5l1.3-3M12 10.5l0-3"/></svg>`,
    widgetNuclearGoal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="4" y="13" width="3" height="7" rx="1"/><rect x="8.5" y="11" width="3" height="9" rx="1"/><rect x="13" y="9" width="3" height="11" rx="1"/><rect x="17.5" y="11" width="3" height="9" rx="1"/></svg>`,
    widgetNuclearHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.6" fill="currentColor" stroke="none"/><path d="M12 12 L7.5 4.21 A9 9 0 0 1 16.5 4.21 Z" fill="currentColor" stroke="none"/><path d="M12 12 L7.5 4.21 A9 9 0 0 1 16.5 4.21 Z" fill="currentColor" stroke="none" transform="rotate(120 12 12)"/><path d="M12 12 L7.5 4.21 A9 9 0 0 1 16.5 4.21 Z" fill="currentColor" stroke="none" transform="rotate(240 12 12)"/></svg>`,
    widgetCobra: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2l2.2 6.2L20 10l-2.6 1.4 1.2 6.6L12 16.4 5.4 18l1.2-6.6L4 10l5.8-1.8L12 2z"/><circle cx="12" cy="9" r="1.2" fill="currentColor" stroke="none"/></svg>`,
    widgetEliteSign: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 3l2.5 4.5L21 5.5l-1.8 4.7 4.4 1.8-5.6 1.2 2 4.3-5.5-1.6L12 21l-2.5-5.1-5.5 1.6 2-4.3-5.6-1.2 4.4-1.8L3 5.5l6.5 2L12 3z"/></svg>`,
    widgetTesoSeal: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5.5" stroke-dasharray="2.5 1.8"/><path d="M12 9.5l1.8 2.5-1.8 2.5-1.8-2.5z"/></svg>`,
    widgetTesoChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><path d="M8 9.5h8"/><path d="M12 15.5l1.3 1.3-1.3 1.3-1.3-1.3z"/></svg>`,
    widgetTesoGoal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="11" width="18" height="4" rx="1"/><path d="M6 13h8" stroke-width="2.5"/><path d="M12 6.5l1.4 1.4-1.4 1.4-1.4-1.4z"/></svg>`,
    widgetTesoHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5.5" stroke-dasharray="2 1.4"/><path d="M12 9.5l1.5 2.5-1.5 2.5-1.5-2.5z"/></svg>`,

    widgetCobraChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><path d="M12 8l2 3h-1.3l.8 3h-3l.8-3H10l2-3z"/></svg>`,
    widgetCobraGoal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="12" width="2.8" height="8" rx="0.8"/><rect x="7.1" y="10" width="2.8" height="10" rx="0.8"/><rect x="11.2" y="8" width="2.8" height="12" rx="0.8"/><rect x="15.3" y="10" width="2.8" height="10" rx="0.8"/><rect x="19.4" y="12" width="2.8" height="8" rx="0.8"/></svg>`,
    widgetWardogsGoal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="9.5" width="18" height="5"/><path d="M7 9.5v5M11 9.5v5M15 9.5v5M19 9.5v5"/><path d="M5 12h6" stroke-width="3"/></svg>`,
    widgetWardogsChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><path d="M8 9h8M8 12h5"/></svg>`,
    widgetWardogsHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9" stroke-dasharray="3 2.4"/><circle cx="12" cy="12" r="3" fill="currentColor" stroke="none"/><path d="M12 3v2.4M12 18.6V21M3 12h2.4M18.6 12H21" opacity="0.7"/></svg>`,
    widgetWardogsCube: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2l8 4.5v9L12 20l-8-4.5v-9L12 2z"/><path d="M4 6.5L12 11l8-4.5M12 11v9"/><circle cx="12" cy="11" r="1.2" fill="currentColor" stroke="none"/></svg>`,
    widgetCobraHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M12 6.5l1.8 4.7 5 .8-3.7 3.4 1 5-4.1-2.4-4.1 2.4 1-5L5 12l5-.8 2-4.7z"/></svg>`,
    widgetCobraShield: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="8.5"/><path d="M12 6l1.6 4.2 4.4.7-3.2 3 .7 4.1-3.5-2-3.5 2 .7-4.1-3.2-3 4.4-.7L12 6z"/></svg>`,
    widgetCobraRadar: `<svg viewBox="0 0 24 24" ${stroke}><ellipse cx="12" cy="12" rx="9" ry="4.5"/><ellipse cx="12" cy="12" rx="6" ry="3"/><ellipse cx="12" cy="12" rx="3" ry="1.5"/><path d="M12 3v18M3 12h18"/><path d="M12 9.5l1.6 2.5-1.6-2.5z"/></svg>`,
    widgetMd3Orb: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="7.5"/><ellipse cx="12" cy="12" rx="7.5" ry="3.4"/><path d="M12 5a7 7 0 0 1 0 14" opacity="0.6"/></svg>`,
    widgetMd3Chat: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="5" width="18" height="14" rx="4"/><path d="M8 10h8M8 13.5h5"/></svg>`,
    widgetMd3Goal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="4" y="10" width="16" height="5" rx="2.5"/><path d="M7 12.5h7" stroke-width="3"/></svg>`,
    widgetMd3HoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3" fill="currentColor" stroke="none"/><path d="M12 4v2.2M12 17.8V20M4 12h2.2M17.8 12H20" opacity="0.7"/></svg>`,
    widgetPixelCube: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2l8 4.5v9L12 20l-8-4.5v-9L12 2z"/><path d="M4 6.5L12 11l8-4.5M12 11v9"/></svg>`,
    widgetPixelChat: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="5" width="18" height="13"/><path d="M8 9h8M8 12h5"/><path d="M3 5l3-1M21 5l-3-1"/></svg>`,
    widgetPixelGoal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="11" width="18" height="4"/><path d="M5 11V8M8 11V8M11 11V8M14 11V8M17 11V8M20 11V8"/><path d="M6 15h9"/></svg>`,
    widgetPixelHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 3l2.2 4.2 4.6.6-3.4 3.2.8 4.6L12 13.4 7.8 15.6l.8-4.6L5.2 7.8l4.6-.6L12 3z"/><path d="M12 7v6"/></svg>`,
    widgetRetrowaveGoal: `<svg viewBox="0 0 24 24" ${stroke}><path d="M5 8a7 7 0 0 1 14 0"/><path d="M3 8h18"/><rect x="3" y="14" width="18" height="4"/><path d="M7 14v4M11 14v4M15 14v4M19 14v4"/><path d="M5 16h7" stroke-width="3"/></svg>`,
    widgetRetrowaveChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M7 5h13v11H10l-3 3V5z"/><path d="M3 9v12l3-3"/><path d="M10 9h7M10 12h4"/></svg>`,
    widgetRetrowaveHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><path d="M8 7a4 4 0 0 1 8 0"/><path d="M4 7h16"/><path d="M5 11h14M6 14h12M8 17h8M10 20h4"/></svg>`,
    widgetRetrowaveSymbol: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="8"/><ellipse cx="12" cy="12" rx="3.4" ry="8"/><path d="M4.5 9h15M4.5 15h15M3 12h18"/></svg>`,
    widgetSfTachometer: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="8.5"/><path d="M12 12l4.6-2.9"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><path d="M4.2 14.4h1.7M5.6 8.5l1.2 1.2M17.8 8.5l-1.2 1.2M18.1 14.4h1.7"/></svg>`,
    widgetSfGoal: `<svg viewBox="0 0 24 24" ${stroke}><path d="M5 7a7 7 0 0 1 14 0"/><path d="M12 7l2.5-1.6"/><rect x="3" y="12.5" width="18" height="4.5"/><path d="M6 12.5v4.5M9 12.5v4.5M12 12.5v4.5M15 12.5v4.5M18 12.5v4.5"/><path d="M4 15h6" stroke-width="2.4"/></svg>`,
    widgetSfChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><circle cx="7.8" cy="10" r="1.1" fill="currentColor" stroke="none"/><circle cx="10.8" cy="10" r="1.1" fill="currentColor" stroke="none"/><circle cx="13.8" cy="10" r="1.1" fill="currentColor" stroke="none"/><circle cx="16.8" cy="10" r="1.1" fill="currentColor" stroke="none"/><path d="M8 13.5h8"/></svg>`,
    widgetSfHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M12 12l4-2.6"/><circle cx="12" cy="12" r="1.3" fill="currentColor" stroke="none"/><path d="M5.2 13.8h1.6M6.6 8.4l1.2 1.1M17.4 8.4l-1.2 1.1M17.2 13.8h1.6"/></svg>`,
    widgetSfCube: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2l8 4.5v9L12 20l-8-4.5v-9L12 2z"/><path d="M4 6.5L12 11l8-4.5M12 11v9"/><path d="M12 11l1.7-1.2-1.7-1.2-1.7 1.2z" fill="currentColor" stroke="none"/></svg>`,
    widgetTerminalCube: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 2l8 4.5v9L12 20l-8-4.5v-9L12 2z"/><path d="M4 6.5L12 11l8-4.5M12 11v9"/><path d="M9.2 13.6l1.6 1.2-1.6 1.2M12.8 16h2.4" stroke-width="1.5"/></svg>`,
    widgetTerminalGoal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="5" width="18" height="14" rx="1.5"/><path d="M6 9h4" stroke-width="2.2"/><path d="M11 9h7M6 12h5M6 15h9"/></svg>`,
    widgetTerminalChat: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H9l-5 4V5z"/><path d="M7 9h6M7 12h9" stroke-width="1.6"/></svg>`,
    widgetTerminalHoloAlert: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="4" width="18" height="16" rx="1.5"/><path d="M6 8l2 1.5L6 11M9.5 11h4"/><path d="M7 15h10"/></svg>`,
    widgetTerminalSysinfo: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="4" width="18" height="16" rx="1.5"/><path d="M6 8h3M6 11h5M6 14h4"/><path d="M13.5 8H18M13.5 11H18M13.5 14H16" stroke-width="1.4"/></svg>`,
    widgetDonatexAi: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><circle cx="10" cy="10" r="1.4" fill="currentColor" stroke="none"/><path d="M15 7.5l.8 1.7 1.7.8-1.7.8-.8 1.7-.8-1.7-1.7-.8 1.7-.8.8-1.7z" fill="currentColor" stroke="none"/></svg>`,
    widgetMusic: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M12 9.4c.6-1 2-1.3 2.9-.4.9.9.6 2.3-.2 3.1-.6.6-1.4 1.2-2.7 2.2-1.3-1-2.1-1.6-2.7-2.2-.8-.8-1.1-2.2-.2-3.1.9-.9 2.3-.6 2.9.4z" fill="currentColor" stroke="none"/></svg>`,
    palette: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 3a9 9 0 1 0 0 18c1.1 0 1.8-.9 1.8-1.8 0-.5-.2-.9-.5-1.2-.3-.3-.5-.7-.5-1.2 0-.9.7-1.6 1.6-1.6H16a4 4 0 0 0 4-4c0-4.4-3.6-8.2-8-8.2z"/><circle cx="7.5" cy="10.5" r="1.2" fill="currentColor"/><circle cx="11" cy="7" r="1.2" fill="currentColor"/><circle cx="15.5" cy="8" r="1.2" fill="currentColor"/></svg>`,
    download: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 4v11m0 0-4-4m4 4 4-4M5 18h14"/></svg>`,
    upload: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 20V9m0 0-4 4m4-4 4 4M5 4h14"/></svg>`,
    grid: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="3" width="18" height="18" rx="1"/><path d="M3 9h18M3 15h18M9 3v18M15 3v18"/></svg>`,
    scenePlay: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M10 8.5v7l6-3.5-6-3.5z" fill="currentColor" stroke="none"/></svg>`,
    sceneBrb: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M8 12h8M8 9h5M8 15h5"/></svg>`,
    sceneEnd: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><rect x="9" y="9" width="6" height="6" fill="currentColor" stroke="none"/></svg>`,
    sceneWheel: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2"/><path d="M12 3v6M12 15v6M3 12h6M15 12h6M5.6 5.6l4.2 4.2M14.2 14.2l4.2 4.2M18.4 5.6l-4.2 4.2M9.8 14.2l-4.2 4.2"/></svg>`,
    sceneTalk: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 5h16v11H8l-4 4V5z"/><path d="M8 9h8M8 12h5"/></svg>`,
    scenePoll: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 19h16M8 19V9M13 19V5M18 19v-7"/></svg>`,
    scenePause: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M10 9v6M14 9v6"/></svg>`,
    sceneGuests: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="9" cy="8" r="3"/><path d="M3 19c0-3 2.7-5 6-5s6 2 6 5"/><circle cx="17" cy="9" r="2.2"/><path d="M15.5 14.6c2.9.3 5 2.2 5 4.4"/></svg>`,
    // editor chrome icons
    trash: `<svg viewBox="0 0 24 24" ${stroke}><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/></svg>`,
    eye: `<svg viewBox="0 0 24 24" ${stroke}><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7-10-7-10-7z"/><circle cx="12" cy="12" r="3"/></svg>`,
    eyeOff: `<svg viewBox="0 0 24 24" ${stroke}><path d="M3 3l18 18M10.6 5.2A10.8 10.8 0 0 1 12 5c6.4 0 10 7 10 7a17.6 17.6 0 0 1-3.2 4.1M6.6 6.6C3.7 8.4 2 12 2 12s3.6 7 10 7c1.4 0 2.6-.3 3.7-.8"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/></svg>`,
    lock: `<svg viewBox="0 0 24 24" ${stroke}><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/></svg>`,
    unlock: `<svg viewBox="0 0 24 24" ${stroke}><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 7.5-2"/></svg>`,
    plus: `<svg viewBox="0 0 24 24" ${stroke}><path d="M12 5v14M5 12h14"/></svg>`,
    save: `<svg viewBox="0 0 24 24" ${stroke}><path d="M5 4h11l3 3v13H5z"/><path d="M8 4v5h7"/><path d="M8 20v-6h8v6"/></svg>`,
    widgetCalibration: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18M3 15h18M9 3v18M15 3v18"/><path d="M3 3h6v6H3zM15 15h6v6h-6z" fill="currentColor" stroke="none"/></svg>`,
    settings: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="3"/><path d="M19.4 13a7.6 7.6 0 0 0 0-2l2-1.5-2-3.4-2.3.9a7.4 7.4 0 0 0-1.7-1L15 3h-4l-.4 2.4a7.4 7.4 0 0 0-1.7 1l-2.3-.9-2 3.4L6.6 11a7.6 7.6 0 0 0 0 2l-2 1.5 2 3.4 2.3-.9c.5.4 1.1.8 1.7 1L10 21h4l.4-2.4c.6-.2 1.2-.6 1.7-1l2.3.9 2-3.4-2-1.5z"/></svg>`,
    link: `<svg viewBox="0 0 24 24" ${stroke}><path d="M9 15l6-6M8 12l-2.5 2.5a3.5 3.5 0 0 0 5 5L13 17M16 12l2.5-2.5a3.5 3.5 0 0 0-5-5L11 7"/></svg>`,
    copy: `<svg viewBox="0 0 24 24" ${stroke}><rect x="9" y="9" width="12" height="12" rx="1.5"/><path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1"/></svg>`,
    terminal: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 9l3 3-3 3M13 15h4"/></svg>`,
    clip: `<svg viewBox="0 0 24 24" ${stroke}><rect x="3" y="6" width="18" height="14" rx="2"/><path d="M3 10h18M8 6 6 10M14 6l-2 4M20 6l-2 4"/></svg>`,
    marker: `<svg viewBox="0 0 24 24" ${stroke}><path d="M6 3h12v18l-6-4.5L6 21V3z"/></svg>`,
    bug: `<svg viewBox="0 0 24 24" ${stroke}><path d="M9 3h6M10 3v5.5L5.5 17a2 2 0 0 0 1.8 3h9.4a2 2 0 0 0 1.8-3L14 8.5V3"/><path d="M7.5 14h9"/></svg>`,
    help: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M9.3 9a2.8 2.8 0 0 1 5.4 1c0 1.7-2.7 2.4-2.7 4"/><circle cx="12" cy="17.4" r="1.2" fill="currentColor" stroke="none"/></svg>`,
    info: `<svg viewBox="0 0 24 24" ${stroke}><circle cx="12" cy="12" r="9"/><path d="M12 11v6"/><circle cx="12" cy="7.6" r="1.2" fill="currentColor" stroke="none"/></svg>`,
    back: `<svg viewBox="0 0 24 24" ${stroke}><path d="M15 5l-7 7 7 7"/></svg>`,
    heart: `<svg viewBox="0 0 24 24"><path d="M12 21s-7-4.35-9.5-8.5C.8 8.9 2.6 5 6.2 5c2 0 3.3 1 4.8 2.7C12.5 6 13.8 5 15.8 5c3.6 0 5.4 3.9 3.7 7.5C19 16.65 12 21 12 21z" fill="currentColor"/></svg>`,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = { ICONS };
  } else {
    root.SharedIcons = { ICONS };
  }
})(typeof window !== "undefined" ? window : globalThis);
