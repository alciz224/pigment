// Une couleur par famille de matières, partout la même (D-104) : cinq teintes que l'œil sépare,
// et le gris pour le reste. Treize couleurs, une par matière, ne se distingueraient plus. Le nom
// reste toujours écrit : la couleur aide à lire une grille, elle ne dit rien seule.
const familles: Record<string, string> = {
  "Mathématiques": "calcul",
  "Français": "langue",
  "Anglais": "etrangere",
  "Arabe": "etrangere",
  "Physique-Chimie": "sciences",
  "Sciences de la vie et de la terre": "sciences",
  "Informatique": "sciences",
  "Histoire": "monde",
  "Géographie": "monde",
  "Éducation civique et morale": "monde",
};

export function couleurMatiere(libelle: string): string {
  return `matiere-${familles[libelle] ?? "autre"}`;
}
