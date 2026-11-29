<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Converter;

use App\User\Infrastructure\Factory\PasskeyWebauthnFactoryInterface;

use function is_array;

use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;
use Symfony\Component\Serializer\Encoder\JsonDecode;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\Exception\NotEncodableValueException;
use Symfony\Component\Serializer\SerializerInterface;
use Webauthn\CredentialRecord;
use Webauthn\PublicKeyCredential;
use Webauthn\PublicKeyCredentialCreationOptions;
use Webauthn\PublicKeyCredentialRequestOptions;

final class PasskeyJsonConverter implements PasskeyJsonConverterInterface
{
    private SerializerInterface $serializer;
    private JsonEncoder $jsonEncoder;

    public function __construct(
        PasskeyWebauthnFactoryInterface $factory,
        ?SerializerInterface $serializer = null,
        ?JsonEncoder $jsonEncoder = null
    ) {
        $this->serializer = $serializer ?? $factory->createSerializer();
        $this->jsonEncoder = $jsonEncoder ?? new JsonEncoder();
    }

    /**
     * @return array<string, scalar|array|null>
     */
    #[\Override]
    public function optionsToArray(object $options): array
    {
        return $this->decodeArray($this->serializer->serialize($options, 'json'));
    }

    #[\Override]
    public function encodeOptions(object $options): string
    {
        return $this->serializer->serialize($options, 'json');
    }

    #[\Override]
    public function decodeCreationOptions(string $json): object
    {
        $options = $this->serializer->deserialize(
            $json,
            PublicKeyCredentialCreationOptions::class,
            'json'
        );

        if (!is_a($options, PublicKeyCredentialCreationOptions::class)) {
            throw new BadRequestHttpException('Invalid passkey creation options.');
        }

        return $options;
    }

    #[\Override]
    public function decodeRequestOptions(string $json): object
    {
        $options = $this->serializer->deserialize(
            $json,
            PublicKeyCredentialRequestOptions::class,
            'json'
        );

        if (!is_a($options, PublicKeyCredentialRequestOptions::class)) {
            throw new BadRequestHttpException('Invalid passkey request options.');
        }

        return $options;
    }

    /**
     * @param array<string, scalar|array|null> $credential
     */
    #[\Override]
    public function decodeCredential(array $credential): object
    {
        try {
            $json = $this->jsonEncoder->encode($credential, JsonEncoder::FORMAT);
        } catch (NotEncodableValueException $exception) {
            throw new BadRequestHttpException('Invalid passkey credential payload.', $exception);
        }

        $publicKeyCredential = $this->serializer->deserialize(
            $json,
            PublicKeyCredential::class,
            'json'
        );

        if (!is_a($publicKeyCredential, PublicKeyCredential::class)) {
            throw new BadRequestHttpException('Invalid passkey credential payload.');
        }

        return $publicKeyCredential;
    }

    #[\Override]
    public function encodeCredentialRecord(object $credentialRecord): string
    {
        return $this->serializer->serialize($credentialRecord, 'json');
    }

    #[\Override]
    public function decodeCredentialRecord(string $json): object
    {
        $credentialRecord = $this->serializer->deserialize(
            $json,
            CredentialRecord::class,
            'json'
        );

        if (!is_a($credentialRecord, CredentialRecord::class)) {
            throw new BadRequestHttpException('Invalid passkey credential record.');
        }

        return $credentialRecord;
    }

    /**
     * @return array<string, scalar|array|null>
     */
    private function decodeArray(string $json): array
    {
        try {
            $payload = $this->jsonEncoder->decode(
                $json,
                JsonEncoder::FORMAT,
                [JsonDecode::ASSOCIATIVE => true]
            );
        } catch (NotEncodableValueException $exception) {
            throw new BadRequestHttpException('Invalid passkey JSON payload.', $exception);
        }

        if (!is_array($payload)) {
            throw new BadRequestHttpException('Invalid passkey JSON payload.');
        }

        return $payload;
    }
}
