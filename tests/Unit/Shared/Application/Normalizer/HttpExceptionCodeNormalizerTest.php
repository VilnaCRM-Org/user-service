<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Normalizer;

use ApiPlatform\GraphQl\Serializer\Exception\HttpExceptionNormalizer;
use App\Shared\Application\Normalizer\HttpExceptionCodeNormalizer;
use App\Shared\Application\Resolver\HttpExceptionErrorCodeResolver;
use App\Tests\Unit\UnitTestCase;
use GraphQL\Error\Error;
use Symfony\Component\HttpKernel\Exception\ConflictHttpException;

final class HttpExceptionCodeNormalizerTest extends UnitTestCase
{
    private HttpExceptionNormalizer $inner;
    private HttpExceptionCodeNormalizer $normalizer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->inner = new HttpExceptionNormalizer();
        $this->normalizer = new HttpExceptionCodeNormalizer(
            $this->inner,
            new HttpExceptionErrorCodeResolver()
        );
    }

    public function testNormalizeKeepsInnerErrorAndAddsCode(): void
    {
        $message = 'Two-factor authentication is already enabled.';
        $error = new Error(
            message: 'Internal',
            path: ['setupTwoFactorUser'],
            previous: new ConflictHttpException($message)
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame($message, $normalized['message']);
        $this->assertSame(['setupTwoFactorUser'], $normalized['path']);
        $this->assertSame(409, $normalized['extensions']['status']);
        $this->assertSame(
            'TWO_FACTOR_ALREADY_ENABLED',
            $normalized['extensions']['code']
        );
    }

    public function testSupportsAndTypesFollowInnerNormalizer(): void
    {
        $error = new Error('x', previous: new ConflictHttpException());

        $this->assertTrue($this->normalizer->supportsNormalization($error));
        $this->assertFalse(
            $this->normalizer->supportsNormalization(new Error('x'))
        );
        $this->assertSame(
            $this->inner->getSupportedTypes(null),
            $this->normalizer->getSupportedTypes(null)
        );
    }
}
