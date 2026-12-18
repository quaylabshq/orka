export const imageLimit = 4;
export const imageBudget = 524_288;
const maxSide = 1600;

export function validImages(images: unknown): images is string[] {
  return (
    Array.isArray(images) &&
    images.length <= imageLimit &&
    images.every(
      (src) =>
        typeof src === "string" &&
        src.length <= imageBudget &&
        /^data:image\/jpeg;base64,[A-Za-z0-9+/]+={0,2}$/.test(src),
    ) &&
    images.reduce((sum, src) => sum + src.length, 0) <= imageBudget
  );
}

async function prepareImage(file: File, budget: number) {
  if (!["image/png", "image/jpeg", "image/webp"].includes(file.type))
    throw new Error("Choose a PNG, JPEG or WebP image.");
  if (file.size > 12 * 1024 * 1024)
    throw new Error("Choose an image smaller than 12 MB.");
  const bitmap = await createImageBitmap(file).catch(() => {
    throw new Error("Couldn’t open this image. Try a different file.");
  });
  try {
    const canvas = document.createElement("canvas");
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Couldn’t prepare the image.");
    // Flatten transparency and strip metadata before sharing any image bytes.
    const side = Math.max(bitmap.width, bitmap.height);
    for (const [size, quality] of [
      [maxSide, 0.9],
      [maxSide, 0.72],
      [1200, 0.7],
      [900, 0.65],
      [640, 0.6],
    ]) {
      const scale = Math.min(1, size / side);
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      context.fillStyle = "white";
      context.fillRect(0, 0, canvas.width, canvas.height);
      context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      const src = canvas.toDataURL("image/jpeg", quality);
      if (src.startsWith("data:image/jpeg;base64,") && src.length <= budget)
        return src;
    }
    throw new Error(
      "These images are too large together. Attach fewer or crop them.",
    );
  } finally {
    bitmap.close();
  }
}

export async function prepareImages(
  files: File[],
  existing: string[],
): Promise<string[]> {
  if (files.length + existing.length > imageLimit)
    throw new Error("Attach up to four images per prompt.");
  let remaining =
    imageBudget - existing.reduce((sum, src) => sum + src.length, 0);
  const images: string[] = [];
  for (const file of files) {
    const src = await prepareImage(
      file,
      remaining / (files.length - images.length),
    );
    images.push(src);
    remaining -= src.length;
  }
  return images;
}
