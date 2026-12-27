import type { AutoEqEntry, AutoEqFormFactor, PeqFilterType } from "../api/types";
import { peqToGeq10 } from "./eqMath";

type BandTuple = [PeqFilterType, number, number, number];
type CatalogTuple = [string, string, string, AutoEqFormFactor, string, number, BandTuple[]];

const SPECS: CatalogTuple[] = [
  ["sennheiser-hd-560s", "Sennheiser", "HD 560S", "open_back", "oratory1990", -5.4, [
    ["PK", 53, -2.6, 1.0], ["LSC", 105, 5.5, 0.71], ["PK", 140, 1.5, 1.4], ["PK", 1350, -1.2, 2.0],
    ["PK", 1750, 2.2, 1.5], ["PK", 3230, -2.0, 2.5], ["PK", 4420, -3.5, 3.0], ["PK", 5600, -1.0, 3.0],
    ["PK", 7000, 2.5, 2.0], ["HSC", 10000, 4.1, 0.71],
  ]],
  ["sennheiser-hd-600", "Sennheiser", "HD 600", "open_back", "autoeq", -5.8, [
    ["LSC", 105, 5.8, 0.71], ["PK", 150, -1.4, 1.1], ["PK", 1200, -0.8, 1.6],
    ["PK", 3300, -1.6, 2.2], ["PK", 6500, 1.8, 2.4], ["HSC", 10000, 2.5, 0.71],
  ]],
  ["sennheiser-hd-650", "Sennheiser", "HD 650", "open_back", "autoeq", -6.0, [
    ["LSC", 105, 6.0, 0.71], ["PK", 180, -2.2, 0.9], ["PK", 1450, -0.6, 2.0],
    ["PK", 3150, -1.1, 2.2], ["PK", 6000, 2.2, 2.0], ["HSC", 10000, 3.8, 0.71],
  ]],
  ["sennheiser-hd-660s", "Sennheiser", "HD 660S", "open_back", "autoeq", -5.6, [
    ["LSC", 105, 5.6, 0.71], ["PK", 190, -1.8, 1.0], ["PK", 2000, 1.2, 1.8],
    ["PK", 5000, -2.1, 3.0], ["PK", 6800, 2.4, 2.0], ["HSC", 10000, 4.0, 0.71],
  ]],
  ["sennheiser-hd-800s", "Sennheiser", "HD 800S", "open_back", "autoeq", -5.5, [
    ["LSC", 105, 5.5, 0.71], ["PK", 130, -1.5, 1.0], ["PK", 1900, 3.2, 1.8],
    ["PK", 4200, -1.4, 2.8], ["PK", 6000, -3.5, 3.2], ["HSC", 10000, -1.5, 0.71],
  ]],
  ["beyerdynamic-dt-770-pro-80", "Beyerdynamic", "DT 770 Pro 80", "closed_back", "autoeq", -5.0, [
    ["LSC", 105, 1.8, 0.71], ["PK", 210, 3.2, 1.4], ["PK", 1100, -1.5, 1.8],
    ["PK", 3800, 4.5, 2.2], ["PK", 6000, -3.8, 3.2], ["PK", 8600, -4.5, 3.5], ["HSC", 11000, -1.5, 0.71],
  ]],
  ["beyerdynamic-dt-770-pro-250", "Beyerdynamic", "DT 770 Pro 250", "closed_back", "autoeq", -4.8, [
    ["LSC", 105, 2.5, 0.71], ["PK", 220, 3.0, 1.3], ["PK", 3900, 4.2, 2.2],
    ["PK", 5900, -4.2, 3.2], ["PK", 8800, -5.2, 3.6], ["HSC", 11000, -2.0, 0.71],
  ]],
  ["beyerdynamic-dt-990-pro-250", "Beyerdynamic", "DT 990 Pro 250", "open_back", "autoeq", -5.0, [
    ["LSC", 105, 4.8, 0.71], ["PK", 160, -3.2, 0.9], ["PK", 1200, 1.4, 1.5],
    ["PK", 3400, 2.2, 2.2], ["PK", 6200, -3.4, 3.0], ["PK", 8500, -6.2, 3.5], ["HSC", 11000, -3.0, 0.71],
  ]],
  ["beyerdynamic-dt-1990-pro", "Beyerdynamic", "DT 1990 Pro", "open_back", "autoeq", -4.5, [
    ["LSC", 105, 4.4, 0.71], ["PK", 210, -2.0, 1.1], ["PK", 3800, 2.5, 2.4],
    ["PK", 5800, -2.5, 3.0], ["PK", 8300, -6.0, 3.5], ["HSC", 11500, -1.8, 0.71],
  ]],
  ["audio-technica-ath-m50x", "Audio-Technica", "ATH-M50x", "closed_back", "autoeq", -4.2, [
    ["LSC", 90, -1.8, 0.71], ["PK", 170, -3.2, 1.1], ["PK", 350, 1.8, 1.5],
    ["PK", 1800, 1.5, 2.0], ["PK", 4200, 3.4, 2.4], ["PK", 6800, -2.8, 3.2], ["PK", 9600, -3.2, 2.8],
  ]],
  ["audio-technica-ath-r70x", "Audio-Technica", "ATH-R70x", "open_back", "autoeq", -5.2, [
    ["LSC", 105, 5.2, 0.71], ["PK", 160, -2.4, 1.0], ["PK", 2100, 1.6, 2.0],
    ["PK", 3800, 1.2, 2.5], ["PK", 6500, -2.2, 3.2], ["HSC", 10000, 2.6, 0.71],
  ]],
  ["sony-wh-1000xm4", "Sony", "WH-1000XM4", "wireless", "autoeq", -4.6, [
    ["LSC", 95, -2.8, 0.71], ["PK", 180, -4.6, 0.9], ["PK", 1400, -1.5, 1.6],
    ["PK", 3200, 3.8, 1.9], ["PK", 5600, -2.4, 3.0], ["HSC", 10000, 2.8, 0.71],
  ]],
  ["sony-wh-1000xm5", "Sony", "WH-1000XM5", "wireless", "autoeq", -4.4, [
    ["LSC", 95, -2.2, 0.71], ["PK", 200, -3.8, 0.9], ["PK", 1250, -1.2, 1.8],
    ["PK", 3300, 3.6, 2.0], ["PK", 6200, -2.0, 2.8], ["HSC", 10000, 2.4, 0.71],
  ]],
  ["sony-mdr-7506", "Sony", "MDR-7506", "closed_back", "autoeq", -4.5, [
    ["LSC", 105, 2.6, 0.71], ["PK", 220, -1.8, 1.1], ["PK", 1100, -1.6, 1.8],
    ["PK", 3400, -3.8, 2.4], ["PK", 4800, -2.2, 3.0], ["PK", 9200, -4.0, 3.0], ["HSC", 11000, 1.5, 0.71],
  ]],
  ["hifiman-sundara", "HiFiMAN", "Sundara", "open_back", "autoeq", -5.5, [
    ["LSC", 105, 5.5, 0.71], ["PK", 180, -1.2, 1.1], ["PK", 2000, 2.8, 1.8],
    ["PK", 4200, -1.6, 2.6], ["PK", 6400, -2.4, 3.0], ["HSC", 10000, -1.5, 0.71],
  ]],
  ["hifiman-edition-xs", "HiFiMAN", "Edition XS", "open_back", "autoeq", -5.8, [
    ["LSC", 105, 5.8, 0.71], ["PK", 1850, 3.6, 1.7], ["PK", 4500, -1.4, 2.5],
    ["PK", 6900, -1.8, 3.0], ["PK", 11800, -3.2, 3.0],
  ]],
  ["akg-k702", "AKG", "K702", "open_back", "autoeq", -6.0, [
    ["LSC", 105, 6.0, 0.71], ["PK", 220, -1.6, 1.2], ["PK", 2100, -3.2, 2.2],
    ["PK", 4200, 2.5, 2.0], ["PK", 6500, -2.8, 3.0], ["HSC", 10000, -1.2, 0.71],
  ]],
  ["akg-k371", "AKG", "K371", "closed_back", "autoeq", -1.8, [
    ["PK", 62, -1.0, 1.2], ["PK", 240, 1.2, 1.4], ["PK", 1600, -0.8, 2.0],
    ["PK", 3800, 1.5, 2.2], ["PK", 6200, -1.4, 3.0], ["HSC", 10000, 1.0, 0.71],
  ]],
  ["philips-shp9500", "Philips", "SHP9500", "open_back", "autoeq", -6.2, [
    ["LSC", 105, 6.2, 0.71], ["PK", 160, -1.8, 1.1], ["PK", 1500, -1.5, 2.0],
    ["PK", 3600, 1.8, 2.4], ["PK", 5800, -4.2, 3.2], ["HSC", 10000, -2.5, 0.71],
  ]],
  ["philips-fidelio-x2hr", "Philips", "Fidelio X2HR", "open_back", "autoeq", -4.4, [
    ["LSC", 95, 2.8, 0.71], ["PK", 190, -3.0, 1.0], ["PK", 1300, 1.2, 1.6],
    ["PK", 3400, 2.4, 2.2], ["PK", 5600, -3.8, 3.2], ["PK", 9800, -2.6, 2.8],
  ]],
  ["hyperx-cloud-ii", "HyperX", "Cloud II", "closed_back", "autoeq", -4.2, [
    ["LSC", 90, 1.6, 0.71], ["PK", 190, -3.4, 1.1], ["PK", 1200, 1.2, 1.7],
    ["PK", 3200, 3.8, 2.0], ["PK", 6500, -2.6, 3.0], ["PK", 8800, -3.2, 3.0],
  ]],
  ["hyperx-cloud-alpha", "HyperX", "Cloud Alpha", "closed_back", "autoeq", -4.0, [
    ["LSC", 95, 1.4, 0.71], ["PK", 180, -3.2, 1.0], ["PK", 1350, 1.0, 1.8],
    ["PK", 3400, 3.2, 2.1], ["PK", 6200, -2.2, 2.8], ["HSC", 10000, 1.2, 0.71],
  ]],
  ["moondrop-chu-ii", "Moondrop", "Chu II", "iem", "autoeq", -3.2, [
    ["LSC", 105, 1.2, 0.71], ["PK", 200, -1.8, 1.1], ["PK", 1200, 0.8, 1.8],
    ["PK", 3100, -1.5, 2.4], ["PK", 5400, 2.4, 2.6], ["HSC", 10000, -1.6, 0.71],
  ]],
  ["moondrop-aria", "Moondrop", "Aria", "iem", "autoeq", -2.8, [
    ["LSC", 100, 1.5, 0.71], ["PK", 240, -1.2, 1.2], ["PK", 1600, 0.8, 1.9],
    ["PK", 3000, -1.6, 2.5], ["PK", 5800, 2.2, 2.5], ["HSC", 10000, 1.2, 0.71],
  ]],
  ["moondrop-blessing-3", "Moondrop", "Blessing 3", "iem", "autoeq", -2.6, [
    ["LSC", 105, 2.2, 0.71], ["PK", 250, 1.0, 1.2], ["PK", 3100, -1.2, 2.5],
    ["PK", 6000, -1.4, 3.0], ["HSC", 10000, 1.5, 0.71],
  ]],
  ["koss-porta-pro", "Koss", "Porta Pro", "open_back", "autoeq", -5.4, [
    ["LSC", 90, 4.2, 0.71], ["PK", 180, -4.5, 0.9], ["PK", 1400, 1.6, 1.8],
    ["PK", 3400, 4.8, 2.0], ["HSC", 9000, 3.2, 0.71],
  ]],
  ["apple-airpods-pro-2", "Apple", "AirPods Pro 2", "wireless", "autoeq", -2.4, [
    ["LSC", 95, 1.2, 0.71], ["PK", 220, -1.6, 1.2], ["PK", 1600, -0.8, 2.0],
    ["PK", 3400, 1.8, 2.2], ["HSC", 9500, 1.6, 0.71],
  ]],
  ["truthear-zero-red", "Truthear", "Zero Red", "iem", "autoeq", -2.2, [
    ["LSC", 100, 1.6, 0.71], ["PK", 260, 0.8, 1.3], ["PK", 2900, -1.0, 2.4],
    ["PK", 6200, -1.2, 3.0], ["HSC", 10000, 1.8, 0.71],
  ]],
];

export const MOCK_AUTOEQ_CATALOG: AutoEqEntry[] = SPECS.map(
  ([id, brand, model, formFactor, source, preamp, rawBands]) => {
    const parametricEq = {
      preamp,
      bands: rawBands.map(([filterType, freqHz, gainDb, q]) => ({
        filterType,
        freqHz,
        gainDb,
        q,
      })),
    };
    return {
      id,
      brand,
      model,
      name: `${brand} ${model}`,
      formFactor,
      source,
      parametricEq,
      eq: peqToGeq10(parametricEq),
    };
  }
);
