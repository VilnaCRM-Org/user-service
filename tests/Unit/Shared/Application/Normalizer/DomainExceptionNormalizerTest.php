<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Normalizer;

use App\Shared\Application\Normalizer\DomainExceptionNormalizer;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\DomainException;
use App\User\Domain\Exception\InvalidPasswordException;
use App\User\Domain\Exception\UserTimedOutException;
use GraphQL\Error\Error;
use Symfony\Contracts\Translation\TranslatorInterface;

final class DomainExceptionNormalizerTest extends UnitTestCase
{
    private DomainException $previousException;
    private DomainExceptionNormalizer $normalizer;
    private TranslatorInterface $translatorMock;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->translatorMock = $this->createMock(TranslatorInterface::class);
        $this->normalizer = new DomainExceptionNormalizer(
            $this->translatorMock,
            [InvalidPasswordException::class => 400]
        );

        $this->previousException = $this->buildPreviousException();
    }

    public function testNormalize(): void
    {
        $errorText = $this->faker->word();

        $this->translatorMock->expects($this->once())
            ->method('trans')
            ->willReturn($errorText);

        $graphqlError = new Error(
            message: $errorText,
            previous: $this->previousException
        );

        $normalizedError = $this->normalizer->normalize($graphqlError);

        $this->assertEquals($errorText, $normalizedError['message']);
    }

    public function testNormalizeAddsCodeStatusAndKeepsErrorShape(): void
    {
        $this->translatorMock->method('trans')->willReturn('Old password');
        $error = new Error(
            message: 'Internal',
            path: ['updateUser'],
            previous: new InvalidPasswordException()
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame('Old password', $normalized['message']);
        $this->assertSame(['updateUser'], $normalized['path']);
        $this->assertSame(
            ['code' => 'INVALID_PASSWORD', 'status' => 400],
            $normalized['extensions']
        );
    }

    public function testNormalizeExposesExceptionDataAsExtensions(): void
    {
        $this->translatorMock->method('trans')->willReturn('Too soon');
        $retryAt = new \DateTimeImmutable('2026-01-02T14:05:00+00:00');
        $error = new Error(
            message: 'Internal',
            previous: new UserTimedOutException($retryAt)
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame(
            'CONFIRMATION_RESEND_TOO_SOON',
            $normalized['extensions']['code']
        );
        $this->assertSame(
            '2026-01-02T14:05:00+00:00',
            $normalized['extensions']['retryAt']
        );
    }

    public function testNormalizeFallsBackToBadRequestForUnmappedException(): void
    {
        $this->translatorMock->method('trans')->willReturn('Unmapped');
        $error = new Error(
            message: 'Internal',
            previous: $this->previousException
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame(400, $normalized['extensions']['status']);
        $this->assertSame('TEST_CODE', $normalized['extensions']['code']);
    }

    public function testNormalizeKeepsExtensionsAlreadyOnTheError(): void
    {
        $this->translatorMock->method('trans')->willReturn('Old password');
        $error = new Error(
            message: 'Internal',
            extensions: ['category' => 'graphql'],
            previous: new InvalidPasswordException()
        );

        $normalized = $this->normalizer->normalize($error);

        $this->assertSame(
            ['category' => 'graphql', 'code' => 'INVALID_PASSWORD', 'status' => 400],
            $normalized['extensions']
        );
    }

    public function testNormalizeUsesTheMappedStatusOverTheDefault(): void
    {
        $normalizer = new DomainExceptionNormalizer(
            $this->translatorMock,
            [InvalidPasswordException::class => 422]
        );
        $this->translatorMock->method('trans')->willReturn('Old password');
        $error = new Error(
            message: 'Internal',
            previous: new InvalidPasswordException()
        );

        $normalized = $normalizer->normalize($error);

        $this->assertSame(422, $normalized['extensions']['status']);
    }

    public function testSupportsNormalizationWithoutPrevious(): void
    {
        $errorText = $this->faker->word();
        $graphqlError = new Error($errorText);

        $supportsNormalization =
            $this->normalizer->supportsNormalization($graphqlError);

        $this->assertFalse($supportsNormalization);
    }

    public function testSupportsNormalization(): void
    {
        $errorText = $this->faker->word();

        $graphqlError = new Error(
            message: $errorText,
            previous: $this->previousException
        );

        $supportsNormalization =
            $this->normalizer->supportsNormalization($graphqlError);

        $this->assertTrue($supportsNormalization);
    }

    public function testSupportsNormalizationWithWrongType(): void
    {
        $error = new \ApiPlatform\ApiResource\Error(
            $this->faker->word(),
            $this->faker->word(),
            $this->faker->numberBetween(200, 500),
            previous: $this->previousException,
        );

        $supportsNormalization =
            $this->normalizer->supportsNormalization($error);

        $this->assertFalse($supportsNormalization);
    }

    public function testGetSupportedTypes(): void
    {
        $expected = [Error::class => false];

        $result = $this->normalizer->getSupportedTypes(null);

        $this->assertEquals($expected, $result);
    }

    private function buildPreviousException(): DomainException
    {
        $exception = $this->createMock(DomainException::class);
        $exception->method('getTranslationTemplate')
            ->willReturn($this->faker->word());
        $exception->method('getTranslationArgs')->willReturn([]);
        $exception->method('getErrorExtensions')->willReturn([]);
        $exception->method('getErrorCode')->willReturn('TEST_CODE');

        return $exception;
    }
}
