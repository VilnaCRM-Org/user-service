<?php

declare(strict_types=1);

namespace App\User\Application\Controller;

use App\User\Domain\Contract\AvatarStorageInterface;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

/**
 * Serves a stored (already re-encoded) avatar. Every upload gets a new unguessable key that is never
 * reused, so the content behind a URL never changes and the response is immutable. A removed or
 * deleted avatar must stop being served soon, so the cache lifetime is one day.
 */
final readonly class AvatarController
{
    public const ROUTE_NAME = 'user_avatar_serve';

    public function __construct(private AvatarStorageInterface $storage)
    {
    }

    public function __invoke(string $key): Response
    {
        $contents = $this->storage->get($key)
            ?? throw new NotFoundHttpException('Avatar not found.');

        return new Response($contents, Response::HTTP_OK, [
            'Content-Type' => 'image/webp',
            'Content-Length' => (string) strlen($contents),
            'Content-Disposition' => 'inline; filename="avatar.webp"',
            'X-Content-Type-Options' => 'nosniff',
            'Cache-Control' => 'public, max-age=86400, immutable',
        ]);
    }
}
