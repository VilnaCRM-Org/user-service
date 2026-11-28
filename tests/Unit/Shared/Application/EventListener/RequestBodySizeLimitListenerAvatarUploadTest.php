<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\EventListener;

use App\Shared\Application\EventListener\RequestBodySizeLimitListener;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\HttpKernel\Exception\HttpException;
use Symfony\Component\HttpKernel\HttpKernelInterface;

final class RequestBodySizeLimitListenerAvatarUploadTest extends UnitTestCase
{
    private const FILE_LIMIT = 2_097_152;
    private const UPLOAD_LIMIT = 2_097_152 + 1_048_576;
    private const UPLOAD_PATH = '/api/users/0194c1a2-0000-7000-8000-000000000000/avatar';

    private RequestBodySizeLimitListener $listener;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();
        $this->listener = new RequestBodySizeLimitListener(65_536, self::FILE_LIMIT);
    }

    public function testAvatarUploadMayCarryTheFileAndMultipartOverhead(): void
    {
        $this->listener->__invoke($this->event(self::UPLOAD_PATH, 'POST', self::UPLOAD_LIMIT));

        $this->addToAssertionCount(1);
    }

    public function testAvatarUploadAboveTheUploadLimitIsRejectedWith413(): void
    {
        try {
            $this->listener->__invoke(
                $this->event(self::UPLOAD_PATH, 'POST', self::UPLOAD_LIMIT + 1)
            );
            $this->fail('Expected HttpException was not thrown');
        } catch (HttpException $exception) {
            $this->assertSame(413, $exception->getStatusCode());
        }
    }

    public function testOtherRoutesKeepTheDefaultLimit(): void
    {
        $this->expectException(HttpException::class);

        $this->listener->__invoke($this->event('/api/users', 'POST', 65_537));
    }

    public function testOtherMethodsOnTheAvatarPathKeepTheDefaultLimit(): void
    {
        $this->expectException(HttpException::class);

        $this->listener->__invoke($this->event(self::UPLOAD_PATH, 'PUT', 65_537));
    }

    public function testNestedPathsAreNotTreatedAsAvatarUploads(): void
    {
        $this->expectException(HttpException::class);

        $this->listener->__invoke(
            $this->event(self::UPLOAD_PATH . '/extra', 'POST', 65_537)
        );
    }

    public function testDefaultsWithoutUploadLimitStillAllowSmallBodies(): void
    {
        $listener = new RequestBodySizeLimitListener();

        $listener->__invoke($this->event(self::UPLOAD_PATH, 'POST', 65_536));

        $this->addToAssertionCount(1);
    }

    private function event(string $path, string $method, int $contentLength): RequestEvent
    {
        $request = Request::create($path, $method);
        $request->headers->set('Content-Length', (string) $contentLength);

        return new RequestEvent(
            $this->createMock(HttpKernelInterface::class),
            $request,
            HttpKernelInterface::MAIN_REQUEST
        );
    }
}
