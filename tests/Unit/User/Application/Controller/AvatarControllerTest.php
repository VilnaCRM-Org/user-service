<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Controller;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Controller\AvatarController;
use App\User\Domain\Contract\AvatarStorageInterface;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

final class AvatarControllerTest extends UnitTestCase
{
    public function testServesTheStoredImageWithSafeHeaders(): void
    {
        $storage = $this->createMock(AvatarStorageInterface::class);
        $storage->method('get')->with('k.webp')->willReturn('IMG');

        $response = (new AvatarController($storage))('k.webp');

        $this->assertSame(200, $response->getStatusCode());
        $this->assertSame('IMG', $response->getContent());
        $this->assertSame('image/webp', $response->headers->get('Content-Type'));
        $this->assertSame('3', $response->headers->get('Content-Length'));
        $this->assertSame('nosniff', $response->headers->get('X-Content-Type-Options'));
        $this->assertSame(
            'inline; filename="avatar.webp"',
            $response->headers->get('Content-Disposition')
        );
        $cacheControl = (string) $response->headers->get('Cache-Control');
        $this->assertStringContainsString('public', $cacheControl);
        $this->assertStringContainsString('max-age=31536000', $cacheControl);
        $this->assertStringContainsString('immutable', $cacheControl);
    }

    public function testUnknownKeyIsNotFound(): void
    {
        $storage = $this->createMock(AvatarStorageInterface::class);
        $storage->method('get')->willReturn(null);

        $this->expectException(NotFoundHttpException::class);

        (new AvatarController($storage))('k.webp');
    }
}
