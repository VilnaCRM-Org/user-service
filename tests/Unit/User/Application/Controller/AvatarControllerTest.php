<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Controller;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Controller\AvatarController;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Exception\AvatarStorageException;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

final class AvatarControllerTest extends UnitTestCase
{
    public function testServesTheStoredImageWithSafeHeaders(): void
    {
        $storage = $this->createMock(AvatarStorageInterface::class);
        $storage->method('get')->with('k.webp')->willReturn('IMG');

        $response = (new AvatarController($storage, 'local'))('k.webp');

        $this->assertSame(200, $response->getStatusCode());
        $this->assertSame('IMG', $response->getContent());
        $this->assertSame('image/webp', $response->headers->get('Content-Type'));
        $this->assertSame('3', $response->headers->get('Content-Length'));
        $this->assertSame('nosniff', $response->headers->get('X-Content-Type-Options'));
        $this->assertSame(
            'inline; filename="avatar.webp"',
            $response->headers->get('Content-Disposition')
        );
        $this->assertSame(
            'immutable, max-age=86400, public',
            $response->headers->get('Cache-Control')
        );
    }

    public function testUnknownKeyIsNotFound(): void
    {
        $storage = $this->createMock(AvatarStorageInterface::class);
        $storage->method('get')->willReturn(null);

        $this->expectException(NotFoundHttpException::class);

        (new AvatarController($storage, 'local'))('k.webp');
    }

    public function testAStorageOutageIsAnUncachedServiceUnavailableProblem(): void
    {
        $storage = $this->createMock(AvatarStorageInterface::class);
        $storage->method('get')->willThrowException(new AvatarStorageException('S3 down'));

        $response = (new AvatarController($storage, 'local'))('k.webp');

        $this->assertSame(503, $response->getStatusCode());
        $this->assertSame('application/problem+json', $response->headers->get('Content-Type'));
        $this->assertStringContainsString(
            'no-store',
            (string) $response->headers->get('Cache-Control')
        );
        $this->assertSame([
            'type' => '/errors/503',
            'title' => 'An error occurred',
            'detail' => 'Avatar storage is temporarily unavailable.',
            'status' => 503,
        ], json_decode((string) $response->getContent(), true));
    }

    public function testTheS3DriverNeverProxiesTheBucketAndAnswersNotFound(): void
    {
        $storage = $this->createMock(AvatarStorageInterface::class);
        $storage->expects($this->never())->method('get');

        $this->expectException(NotFoundHttpException::class);
        $this->expectExceptionMessage('Avatar not found.');

        (new AvatarController($storage, 's3'))('k.webp');
    }
}
