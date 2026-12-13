FROM node:24-bookworm-slim
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY src src
COPY index.html tsconfig.json vite.config.ts ./
CMD ["npm", "run", "dev", "--", "--host", "0.0.0.0", "--strictPort"]
