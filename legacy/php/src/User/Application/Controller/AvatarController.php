<?php

declare(strict_types=1);

namespace App\User\Application\Controller;

use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Exception\AvatarStorageException;
use App\User\Infrastructure\Factory\AvatarStorageFactory;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

/**
 * Serves a stored (already re-encoded) avatar. Every upload gets a new unguessable key that is never
 * reused, so the content behind a URL never changes and the response is immutable. A removed or
 * deleted avatar must stop being served soon, so the cache lifetime is one day.
 *
 * With the `s3` driver avatarUrl points at the CDN in front of the bucket, so this route would only
 * make PHP proxy S3 for anonymous callers: it answers 404 there. A storage outage answers 503.
 */
final readonly class AvatarController
{
    public const ROUTE_NAME = 'user_avatar_serve';

    public function __construct(
        private AvatarStorageInterface $storage,
        private string $driver
    ) {
    }

    public function __invoke(string $key): Response
    {
        if ($this->driver === AvatarStorageFactory::DRIVER_S3) {
            throw new NotFoundHttpException('Avatar not found.');
        }

        try {
            $contents = $this->storage->get($key);
        } catch (AvatarStorageException) {
            return $this->unavailable();
        }

        return $this->image($contents ?? throw new NotFoundHttpException('Avatar not found.'));
    }

    private function image(string $contents): Response
    {
        return new Response($contents, Response::HTTP_OK, [
            'Content-Type' => 'image/webp',
            'Content-Length' => strlen($contents),
            'Content-Disposition' => 'inline; filename="avatar.webp"',
            'X-Content-Type-Options' => 'nosniff',
            'Cache-Control' => 'public, max-age=86400, immutable',
        ]);
    }

    private function unavailable(): Response
    {
        return new JsonResponse([
            'type' => '/errors/503',
            'title' => 'An error occurred',
            'detail' => 'Avatar storage is temporarily unavailable.',
            'status' => Response::HTTP_SERVICE_UNAVAILABLE,
        ], Response::HTTP_SERVICE_UNAVAILABLE, [
            'Content-Type' => 'application/problem+json',
            'Cache-Control' => 'no-store',
        ]);
    }
}
