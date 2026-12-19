// Sections that register themselves on import, so adding one to the gallery is a single import line in main.tsx.
import type { ComponentType } from "react";

export type GallerySection = {
  id: string;
  label: string;
  Section: ComponentType;
};

export const sections: GallerySection[] = [];

export function addSection(section: GallerySection) {
  sections.push(section);
}
